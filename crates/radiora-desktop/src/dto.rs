//! IPC DTOs of the saved read model (#403, feat A of #385) and their validation at the trust
//! boundary. Names and shapes are recorded in `docs/design/v3-ipc-read-model.md`.
//!
//! JSON from the WebView is untrusted: requests reject unknown fields. Responses carry
//! logical IDs, bodies, opaque body versions and the publication generation only; no Loro
//! type, TreeID, graph index, SQL text or file path crosses this boundary, and storage
//! causes stay in the logs.

use crate::error_dto::ErrorDto;
use radiora_core::app::{BlockContent, BlockView, BodyView, TargetView, TopicView, WorkspaceView};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Upper bound of one body (and one reference heading) in UTF-8 bytes, so that a single
/// value in an IPC message stays bounded. Shared with the body writes (`write_dto`).
pub const MAX_BODY_BYTES: usize = 1024 * 1024;

/// The largest generation a JavaScript number represents exactly (`Number.MAX_SAFE_INTEGER`).
pub const MAX_GENERATION: u64 = (1 << 53) - 1;

/// Request of `read_saved_workspace`. It has no field yet; any field is rejected.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadSavedWorkspaceRequest {}

/// Validates the raw `request` argument; a missing argument is invalid too, so that every
/// malformed call is answered with `invalid_request` rather than a Tauri error string.
pub fn parse_request<T: DeserializeOwned>(raw: Option<serde_json::Value>) -> Result<T, ErrorDto> {
    let raw = raw.ok_or_else(|| ErrorDto::invalid_request("the request argument is missing"))?;
    // serde also accepts a struct as a sequence; the contract is a JSON object only.
    if !raw.is_object() {
        return Err(ErrorDto::invalid_request("the request is not an object"));
    }
    serde_json::from_value(raw).map_err(|error| ErrorDto::invalid_request(&error.to_string()))
}

/// Refuses a generation JavaScript could not represent exactly.
pub fn safe_generation(version: u64) -> Result<u64, ErrorDto> {
    if version > MAX_GENERATION {
        tracing::error!(version, "the generation exceeds a safe JavaScript number");
        return Err(ErrorDto::storage());
    }
    Ok(version)
}

/// Response of `read_saved_workspace`: the saved read model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedWorkspaceDto {
    /// Read-model publication generation: only grows; orders responses so that an older one
    /// never overwrites a newer state. Never a write precondition.
    pub generation: u64,
    /// Live Topics in document order.
    pub topics: Vec<TopicDto>,
}

/// One Topic: `blocks[0]` is the root, then its live descendants in outline order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicDto {
    pub blocks: Vec<BlockRowDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockRowDto {
    /// Logical Block ID (UUIDv7).
    pub id: String,
    /// `null` only for the Topic root.
    pub parent_id: Option<String>,
    /// `0` for the Topic root.
    pub depth: usize,
    #[serde(flatten)]
    pub content: BlockContentDto,
}

/// `kind` tells whether the row owns its body or shows a reference target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum BlockContentDto {
    Block {
        body: String,
        body_version: String,
    },
    Reference {
        target: TargetDto,
        heading: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetDto {
    /// Logical ID of the representative Block, also when it is trashed or missing.
    pub id: String,
    #[serde(flatten)]
    pub state: TargetStateDto,
}

/// `live` carries the representative's body read-only; `trashed` (restorable) and `missing`
/// (purged or unresolved) carry no body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "state",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum TargetStateDto {
    Live { body: String, body_version: String },
    Trashed,
    Missing,
}

impl TryFrom<WorkspaceView> for SavedWorkspaceDto {
    type Error = ErrorDto;

    fn try_from(view: WorkspaceView) -> Result<Self, ErrorDto> {
        Ok(Self {
            generation: safe_generation(view.version)?,
            topics: view
                .topics
                .into_iter()
                .map(TopicDto::try_from)
                .collect::<Result<_, _>>()?,
        })
    }
}

impl TryFrom<TopicView> for TopicDto {
    type Error = ErrorDto;

    fn try_from(topic: TopicView) -> Result<Self, ErrorDto> {
        Ok(Self {
            blocks: topic
                .blocks
                .into_iter()
                .map(BlockRowDto::try_from)
                .collect::<Result<_, _>>()?,
        })
    }
}

impl TryFrom<BlockView> for BlockRowDto {
    type Error = ErrorDto;

    fn try_from(block: BlockView) -> Result<Self, ErrorDto> {
        let id = block.id.to_string();
        let content = match block.content {
            BlockContent::Body(body) => {
                let (body, body_version) = bounded_body(&id, body)?;
                BlockContentDto::Block { body, body_version }
            }
            BlockContent::Reference {
                target,
                heading,
                resolved,
            } => {
                if heading
                    .as_ref()
                    .is_some_and(|text| text.len() > MAX_BODY_BYTES)
                {
                    return Err(ErrorDto::body_too_large(&id));
                }
                let state = match resolved {
                    TargetView::Live(body) => {
                        let (body, body_version) = bounded_body(&id, body)?;
                        TargetStateDto::Live { body, body_version }
                    }
                    TargetView::Trashed => TargetStateDto::Trashed,
                    TargetView::Missing => TargetStateDto::Missing,
                };
                BlockContentDto::Reference {
                    target: TargetDto {
                        id: target.to_string(),
                        state,
                    },
                    heading,
                }
            }
        };
        Ok(Self {
            id,
            parent_id: block.parent.map(|parent| parent.to_string()),
            depth: block.depth,
            content,
        })
    }
}

fn bounded_body(row: &str, body: BodyView) -> Result<(String, String), ErrorDto> {
    if body.text.len() > MAX_BODY_BYTES {
        return Err(ErrorDto::body_too_large(row));
    }
    Ok((body.text, body.version.as_str().to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error_dto::ErrorKind;
    use radiora_core::app::BodyVersion;
    use radiora_core::model::BlockId;
    use serde_json::json;

    const ROOT: &str = "0190a6e0-0000-7000-8000-000000000001";
    const CHILD: &str = "0190a6e0-0000-7000-8000-000000000002";
    const LIVE_REF: &str = "0190a6e0-0000-7000-8000-000000000003";
    const TRASHED_REF: &str = "0190a6e0-0000-7000-8000-000000000004";
    const MISSING_REF: &str = "0190a6e0-0000-7000-8000-000000000005";
    const TRASHED: &str = "0190a6e0-0000-7000-8000-000000000006";
    const MISSING: &str = "0190a6e0-0000-7000-8000-000000000007";

    fn id(text: &str) -> BlockId {
        text.parse().expect("fixed UUIDv7")
    }

    fn body(text: &str, version: &str) -> BodyView {
        BodyView {
            text: text.into(),
            version: BodyVersion::new(version),
        }
    }

    fn row(own: &str, parent: Option<&str>, depth: usize, content: BlockContent) -> BlockView {
        BlockView {
            id: id(own),
            parent: parent.map(id),
            depth,
            content,
        }
    }

    fn reference(target: &str, heading: Option<&str>, resolved: TargetView) -> BlockContent {
        BlockContent::Reference {
            target: id(target),
            heading: heading.map(Into::into),
            resolved,
        }
    }

    fn sample() -> WorkspaceView {
        WorkspaceView {
            version: 7,
            topics: vec![TopicView {
                blocks: vec![
                    row(
                        ROOT,
                        None,
                        0,
                        BlockContent::Body(body("根\r\n🌱", "v-root")),
                    ),
                    row(
                        CHILD,
                        Some(ROOT),
                        1,
                        BlockContent::Body(body("子", "v-child")),
                    ),
                    row(
                        LIVE_REF,
                        Some(CHILD),
                        2,
                        reference(
                            CHILD,
                            Some("見出し"),
                            TargetView::Live(body("子", "v-child")),
                        ),
                    ),
                    row(
                        TRASHED_REF,
                        Some(ROOT),
                        1,
                        reference(TRASHED, None, TargetView::Trashed),
                    ),
                    row(
                        MISSING_REF,
                        Some(ROOT),
                        1,
                        reference(MISSING, None, TargetView::Missing),
                    ),
                ],
            }],
        }
    }

    /// The contract recorded in `docs/design/v3-ipc-read-model.md`. The same file is parsed by
    /// the frontend schema test (`vitest/v3/saved_workspace_dto.test.ts`).
    #[test]
    fn the_saved_workspace_serializes_to_the_recorded_shape() {
        let recorded: serde_json::Value =
            serde_json::from_str(include_str!("../contract/saved_workspace.json")).expect("json");
        let dto = SavedWorkspaceDto::try_from(sample()).expect("within limits");
        assert_eq!(serde_json::to_value(&dto).expect("json"), recorded);
    }

    #[test]
    fn the_request_is_an_empty_object_and_rejects_unknown_fields() {
        let parse = parse_request::<ReadSavedWorkspaceRequest>;
        assert!(parse(Some(json!({}))).is_ok());
        for raw in [
            None,
            Some(json!({"path": "C:/Users"})),
            Some(json!({"topicId": ROOT})),
            Some(json!(null)),
            Some(json!([])),
        ] {
            let error = parse(raw).expect_err("invalid");
            assert_eq!(error.kind, ErrorKind::InvalidRequest);
            assert!(!error.message.contains("C:/"), "no echo of the input");
        }
    }

    #[test]
    fn bodies_and_headings_over_the_limit_are_refused_with_their_block() {
        let at_limit = "a".repeat(MAX_BODY_BYTES);
        let over = "あ".repeat(MAX_BODY_BYTES / 3 + 1);
        assert!(over.len() > MAX_BODY_BYTES && over.chars().count() < MAX_BODY_BYTES);
        let cases = [
            (BlockContent::Body(body(&at_limit, "v")), None),
            (BlockContent::Body(body(&over, "v")), Some(ROOT)),
            (
                reference(CHILD, None, TargetView::Live(body(&over, "v"))),
                Some(ROOT),
            ),
            (
                reference(CHILD, Some(&over), TargetView::Missing),
                Some(ROOT),
            ),
        ];
        for (content, refused) in cases {
            let result = BlockRowDto::try_from(row(ROOT, None, 0, content));
            match refused {
                None => assert!(result.is_ok()),
                Some(block) => {
                    let error = result.expect_err("over the limit");
                    assert_eq!(error.kind, ErrorKind::BodyTooLarge);
                    assert_eq!(error.block_id.as_deref(), Some(block));
                }
            }
        }
    }

    #[test]
    fn the_generation_stays_within_a_safe_javascript_number() {
        let mut view = sample();
        view.version = MAX_GENERATION;
        assert!(SavedWorkspaceDto::try_from(view.clone()).is_ok());
        view.version = MAX_GENERATION + 1;
        let error = SavedWorkspaceDto::try_from(view).expect_err("unsafe");
        assert_eq!(error.kind, ErrorKind::Storage);
    }
}
