//! Structure side of Enter split and line-start Backspace join (#381, #404).
//!
//! Display order depends on which Blocks are expanded. Fold is a local UI setting outside the
//! document, so callers pass it as `is_expanded`; the outline never stores it.
use super::{Outline, Slot, StructureError};
use crate::model::id::BlockId;

impl Outline {
    /// Places a Block created by Enter right below `original` in display order: the first child
    /// when `original` has children and is expanded, otherwise the next sibling. Enter on a
    /// document root always creates its first child; roots are never split.
    pub fn insert_below(
        &mut self,
        original: BlockId,
        id: BlockId,
        expanded: bool,
    ) -> Result<(), StructureError> {
        let slot = self.live_slot(original)?;
        if slot == Slot::DocumentRoot || (expanded && !self.children(original).is_empty()) {
            self.require_new(id)?;
            self.attach(id, Slot::Child { parent: original }, Some(0));
            return Ok(());
        }
        self.insert_after(original, id)
    }

    /// Enter at the start of a non-empty body: an empty Block becomes the previous sibling and
    /// the original keeps its ID, body and children.
    pub fn insert_before(&mut self, sibling: BlockId, id: BlockId) -> Result<(), StructureError> {
        let Slot::Child { parent } = self.live_slot(sibling)? else {
            return Err(StructureError::IsDocumentRoot { id: sibling });
        };
        self.require_new(id)?;
        let at = self.position_in_parent(parent, sibling);
        self.attach(id, Slot::Child { parent }, at);
        Ok(())
    }

    /// The Block shown right before `id`: the parent for a first child, otherwise the last
    /// visible descendant of the previous sibling. `None` for document roots, trashed and
    /// unknown Blocks.
    pub fn previous_in_view(
        &self,
        id: BlockId,
        is_expanded: impl Fn(BlockId) -> bool,
    ) -> Option<BlockId> {
        let Ok(Slot::Child { parent }) = self.live_slot(id) else {
            return None;
        };
        let index = self.position_in_parent(parent, id)?;
        let Some(mut current) = index.checked_sub(1).map(|i| self.children(parent)[i]) else {
            return Some(parent);
        };
        while is_expanded(current)
            && let Some(last) = self.children(current).last()
        {
            current = *last;
        }
        Some(current)
    }

    /// Joins `id` into `into`, which the caller determined with `previous_in_view`. The ID of
    /// `id` is retired and never issued again; its children keep their IDs and order.
    ///
    /// Children go to the end of `into`'s children. When `into` is the parent of `id`, they take
    /// the place of `id` instead, so the display order does not change (see the design memo).
    pub fn join_into(&mut self, id: BlockId, into: BlockId) -> Result<(), StructureError> {
        let Slot::Child { parent } = self.live_slot(id)? else {
            return Err(StructureError::IsDocumentRoot { id });
        };
        if self.live_slot(into)? == Slot::DocumentRoot {
            return Err(StructureError::IsDocumentRoot { id: into });
        }
        if self.subtree(id).contains(&into) {
            return Err(StructureError::IntoOwnSubtree {
                moved: id,
                target: into,
            });
        }
        let kids = self.children(id).to_vec();
        let mut at = if into == parent {
            self.position_in_parent(parent, id)
        } else {
            None
        };
        self.detach(id);
        self.slots.remove(&id);
        self.children.remove(&id);
        self.retired.insert(id);
        for kid in kids {
            self.attach(kid, Slot::Child { parent: into }, at);
            at = at.map(|i| i + 1);
        }
        Ok(())
    }
}
