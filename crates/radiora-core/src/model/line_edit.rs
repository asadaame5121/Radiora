//! Pure plans for Enter split and line-start Backspace join (#381, #404).
//!
//! A plan reads the outline and Block contents and says what to change; it does not mutate.
//! Applying a plan changes the structure only; the caller writes the returned bodies in the
//! same document change, so both form one shared-history item.
use super::block::{Block, BlockContent, Presence};
use super::id::BlockId;
use super::markdown_links::internal_links;
use super::outline::{Outline, Slot, StructureError};
use super::relation::Relation;
use super::split_point::{CaretError, SplitPoint, split_point};

/// What Enter does. The new Block always receives only body text: links, Relations, reference
/// targets, aliases, fold and legacy data stay with the original ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SplitPlan {
    /// The original keeps `head`; the new Block below receives `tail`.
    Split { head: String, tail: String },
    /// Caret at the start of a non-empty body: an empty Block becomes the previous sibling.
    EmptyBefore,
    /// Caret at the end, an empty body, a document root or a reference item: an empty Block
    /// below (the first child of a root or of an expanded parent, otherwise the next sibling).
    EmptyBelow,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SplitError {
    #[error(transparent)]
    Structure(#[from] StructureError),
    #[error(transparent)]
    Caret(#[from] CaretError),
}

/// Plans Enter at `caret` (UTF-8 byte offset) in the body of live Block `id`.
pub fn plan_split(
    outline: &Outline,
    id: BlockId,
    content: &BlockContent,
    caret: usize,
) -> Result<SplitPlan, SplitError> {
    let slot = live_slot(outline, id)?;
    let markdown = match content {
        BlockContent::Reference(_) => return Ok(SplitPlan::EmptyBelow),
        BlockContent::Owned(owned) => owned.markdown.as_str(),
    };
    // Roots are never split, wherever the caret is; the caret is still validated.
    let point = split_point(markdown, caret)?;
    if slot == Slot::DocumentRoot {
        return Ok(SplitPlan::EmptyBelow);
    }
    Ok(match point {
        SplitPoint::Start => SplitPlan::EmptyBefore,
        SplitPoint::End => SplitPlan::EmptyBelow,
        SplitPoint::Middle(at) => SplitPlan::Split {
            head: markdown[..at].to_owned(),
            tail: markdown[at..].to_owned(),
        },
    })
}

impl SplitPlan {
    /// Places `new` (a freshly issued UUIDv7). `expanded` is the fold state of `original`.
    pub fn apply(
        &self,
        outline: &mut Outline,
        original: BlockId,
        new: BlockId,
        expanded: bool,
    ) -> Result<(), StructureError> {
        match self {
            Self::EmptyBefore => outline.insert_before(original, new),
            Self::Split { .. } | Self::EmptyBelow => outline.insert_below(original, new, expanded),
        }
    }
}

/// Information attached to a Block that a join would silently break. Any non-zero count
/// rejects the join; references are never re-targeted automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct JoinBlockers {
    /// Internal links to the Block, from any body, including trashed ones and its own.
    pub inbound_links: usize,
    /// Relations with the Block as either endpoint, whatever their status.
    pub relations: usize,
    /// Reference items whose target is the Block.
    pub reference_items: usize,
    pub aliases: usize,
    /// Legacy records and old-ID→new-ID mappings, counted by the caller.
    pub legacy: usize,
}

impl JoinBlockers {
    /// Counts what is attached to `target`. `blocks` must include trashed Blocks.
    pub fn count<'a>(
        target: BlockId,
        blocks: impl IntoIterator<Item = &'a Block>,
        relations: impl IntoIterator<Item = &'a Relation>,
        legacy: usize,
    ) -> Self {
        let mut blockers = Self {
            legacy,
            ..Self::default()
        };
        for block in blocks {
            match &block.content {
                BlockContent::Owned(owned) => {
                    blockers.inbound_links += internal_links(&owned.markdown)
                        .iter()
                        .filter(|link| link.target == target)
                        .count();
                    if block.id == target {
                        blockers.aliases = owned.aliases.len();
                    }
                }
                BlockContent::Reference(reference) => {
                    if reference.target() == target {
                        blockers.reference_items += 1;
                    }
                }
            }
        }
        blockers.relations = relations
            .into_iter()
            .filter(|relation| relation.source == target || relation.target == target)
            .count();
        blockers
    }

    /// The count shown as "参照されているため結合できません（n件）".
    pub fn total(&self) -> usize {
        self.inbound_links + self.relations + self.reference_items + self.aliases + self.legacy
    }
}

/// The joined Block survives as `into`, with `body`; the caret goes to `seam` (byte offset).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinPlan {
    pub into: BlockId,
    pub body: String,
    pub seam: usize,
}

/// Why Backspace at the start of a body does nothing without an error message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinSkipped {
    /// Backspace at the start of a document root: documents are not merged.
    DocumentRoot,
    /// The first child of a root would join into the root.
    IntoDocumentRoot,
    /// The Block or the one before it is a reference item.
    ReferenceItem,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum JoinError {
    #[error(transparent)]
    Structure(#[from] StructureError),
    #[error("join does nothing here: {0:?}")]
    Skipped(JoinSkipped),
    /// Nothing changes; the UI shows the count and a way to inspect the referrers.
    #[error("block is referenced and cannot be joined ({} items)", .0.total())]
    Referenced(JoinBlockers),
}

/// Plans Backspace at the start of the body of live Block `id`. Structural no-ops are checked
/// before blockers, so a root never reports references.
pub fn plan_join<'a>(
    outline: &Outline,
    id: BlockId,
    is_expanded: impl Fn(BlockId) -> bool,
    content_of: impl Fn(BlockId) -> Option<&'a BlockContent>,
    blockers: &JoinBlockers,
) -> Result<JoinPlan, JoinError> {
    if live_slot(outline, id)? == Slot::DocumentRoot {
        return Err(JoinError::Skipped(JoinSkipped::DocumentRoot));
    }
    let into = outline
        .previous_in_view(id, is_expanded)
        .ok_or(StructureError::UnknownBlock { id })?;
    if outline.slot(into) == Some(Slot::DocumentRoot) {
        return Err(JoinError::Skipped(JoinSkipped::IntoDocumentRoot));
    }
    let owned = |block| match content_of(block) {
        None => Err(JoinError::Structure(StructureError::UnknownBlock {
            id: block,
        })),
        Some(BlockContent::Reference(_)) => Err(JoinError::Skipped(JoinSkipped::ReferenceItem)),
        Some(BlockContent::Owned(owned)) => Ok(owned),
    };
    let (joined, previous) = (owned(id)?, owned(into)?);
    if blockers.total() > 0 {
        return Err(JoinError::Referenced(*blockers));
    }
    Ok(JoinPlan {
        into,
        body: format!("{}{}", previous.markdown, joined.markdown),
        seam: previous.markdown.len(),
    })
}

impl JoinPlan {
    /// Moves the children of `id` under `into` and retires `id`.
    pub fn apply(&self, outline: &mut Outline, id: BlockId) -> Result<(), StructureError> {
        outline.join_into(id, self.into)
    }
}

/// The slot of a live Block, with the same errors as the structure edits.
fn live_slot(outline: &Outline, id: BlockId) -> Result<Slot, StructureError> {
    match outline.presence(id) {
        None => Err(StructureError::UnknownBlock { id }),
        Some(Presence::Trashed(_)) => Err(StructureError::InTrash { id }),
        Some(Presence::Live) => outline.slot(id).ok_or(StructureError::UnknownBlock { id }),
    }
}
