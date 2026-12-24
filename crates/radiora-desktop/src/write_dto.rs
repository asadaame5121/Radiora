//! IPC DTOs of the body writes (#419, feat B of #385). Names and shapes are recorded in
//! `docs/design/v3-ipc-read-model.md`. Requests reject unknown fields and never echo input.

use crate::dto::{MAX_BODY_BYTES, parse_request, safe_generation};
use crate::error_dto::ErrorDto;
use radiora_core::app::{BodyVersion, DocumentCommand, Request, RequestId, Saved};
use radiora_core::model::BlockId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Bound of the opaque body version in a request; issued tokens are far shorter.
const MAX_BODY_VERSION_BYTES: usize = 256;

/// Request of `save_block_body`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SaveBlockBodyRequest {
    request_id: Uuid,
    block_id: String,
    base_body_version: String,
    body: String,
}

/// Validates the raw `request` of `save_block_body` into a core request.
pub fn parse_save(raw: Option<serde_json::Value>) -> Result<Request, ErrorDto> {
    let request: SaveBlockBodyRequest = parse_request(raw)?;
    let id: BlockId = request
        .block_id
        .parse()
        .map_err(|_| ErrorDto::invalid_request("blockId is not a UUIDv7"))?;
    let base = request.base_body_version;
    if base.is_empty() || base.len() > MAX_BODY_VERSION_BYTES {
        return Err(ErrorDto::invalid_request(
            "baseBodyVersion is out of bounds",
        ));
    }
    if request.body.len() > MAX_BODY_BYTES {
        return Err(ErrorDto::body_too_large(&id.to_string()));
    }
    Ok(Request {
        id: RequestId::new(request.request_id),
        command: DocumentCommand::UpdateBody {
            id,
            base: BodyVersion::new(base),
            body: request.body,
        },
    })
}

/// Request of `retry_pending_save` and `reopen_workspace`; any field is rejected.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmptyRequest {}

/// Response of `save_block_body` and `retry_pending_save`: sent only once the change is durable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedBodyDto {
    pub request_id: String,
    pub block_id: String,
    /// The body version right after this request, also for a replay.
    pub body_version: String,
    pub generation: u64,
    /// `true` when the request had already been saved and this is its recorded result.
    pub replayed: bool,
}

impl TryFrom<Saved> for SavedBodyDto {
    type Error = ErrorDto;

    fn try_from(saved: Saved) -> Result<Self, ErrorDto> {
        Ok(Self {
            request_id: saved.request.to_string(),
            block_id: saved.block.to_string(),
            body_version: saved.body.as_str().to_owned(),
            generation: safe_generation(saved.version)?,
            replayed: saved.replayed,
        })
    }
}

/// Response of `reopen_workspace`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ReopenedDto {
    /// `false` when nothing was pending and the open workspace was kept.
    pub reopened: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error_dto::ErrorKind;
    use serde_json::{Value, json};

    /// Also parsed by the frontend schema test (`vitest/v3/block_body_dto.test.ts`).
    fn contract() -> Value {
        serde_json::from_str(include_str!("../contract/block_body_write.json")).expect("json")
    }

    fn request_with(field: &str, value: Value) -> Value {
        let mut request = contract()["saveRequest"].clone();
        request[field] = value;
        request
    }

    fn refusal(raw: Value) -> ErrorKind {
        parse_save(Some(raw)).expect_err("refused").kind
    }

    #[test]
    fn the_recorded_save_request_becomes_an_update_of_that_block() {
        let request = parse_save(Some(contract()["saveRequest"].clone())).expect("valid");
        assert_eq!(
            request.id.to_string(),
            "0190a6e0-0000-7000-8000-0000000000a1"
        );
        assert_eq!(
            request.command,
            DocumentCommand::UpdateBody {
                id: "0190a6e0-0000-7000-8000-000000000001"
                    .parse()
                    .expect("fixed UUIDv7"),
                base: BodyVersion::new("v-root"),
                body: "根\r\n🌱".into(),
            }
        );
    }

    #[test]
    fn responses_serialize_to_the_recorded_shape() {
        let request = parse_save(Some(contract()["saveRequest"].clone())).expect("valid");
        let saved = Saved {
            request: request.id,
            block: request.command.target(),
            version: 8,
            body: BodyVersion::new("v-root-2"),
            replayed: false,
        };
        let dto = SavedBodyDto::try_from(saved).expect("dto");
        assert_eq!(
            serde_json::to_value(dto).expect("json"),
            contract()["saved"]
        );
        assert_eq!(
            serde_json::to_value(ReopenedDto { reopened: true }).expect("json"),
            contract()["reopened"]
        );
    }

    #[test]
    fn malformed_save_requests_are_refused() {
        for raw in [
            request_with("path", json!("C:/Users")),
            request_with("generation", json!(7)),
            request_with("requestId", json!("1")),
            request_with("blockId", json!("0190a6e0-0000-4000-8000-000000000001")),
            request_with("baseBodyVersion", json!("")),
            request_with("baseBodyVersion", json!("v".repeat(257))),
            request_with("baseBodyVersion", json!(7)),
            request_with("body", json!(null)),
            json!({}),
            json!([]),
        ] {
            assert_eq!(refusal(raw), ErrorKind::InvalidRequest);
        }
        assert!(parse_save(None).is_err());
        assert!(parse_request::<EmptyRequest>(Some(json!({}))).is_ok());
        assert!(parse_request::<EmptyRequest>(Some(json!({"force": true}))).is_err());
    }

    #[test]
    fn the_body_limit_counts_utf8_bytes() {
        let at_limit = request_with("body", json!("a".repeat(MAX_BODY_BYTES)));
        assert!(parse_save(Some(at_limit)).is_ok());
        let over = "あ".repeat(MAX_BODY_BYTES / 3 + 1);
        assert!(over.chars().count() < MAX_BODY_BYTES);
        let error = parse_save(Some(request_with("body", json!(over)))).expect_err("over");
        assert_eq!(error.kind, ErrorKind::BodyTooLarge);
        assert_eq!(
            error.block_id.as_deref(),
            Some("0190a6e0-0000-7000-8000-000000000001")
        );
    }
}
