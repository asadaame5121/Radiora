//! The error DTO every command answers with. Names are recorded in
//! `docs/design/v3-ipc-read-model.md`; storage causes stay in the logs.

use crate::dto::MAX_BODY_BYTES;
use radiora_core::app::{CommandError, PlanError};
use radiora_core::model::BlockId;
use serde::Serialize;

/// Stable error kinds the frontend branches on. Messages are for display only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// The request failed validation.
    InvalidRequest,
    /// The workspace could not be opened in this process.
    WorkspaceUnavailable,
    /// A write is running; read again after it settles. Reads never wait for it.
    Busy,
    /// Another applied change is not durable yet; reads and other writes are refused until it is.
    PersistPending,
    /// This change is applied but could not be made durable; it awaits `retry_pending_save`.
    PersistFailed,
    /// `retry_pending_save` found no applied change awaiting persistence.
    NothingToRetry,
    /// The workspace must be reopened.
    RecoveryRequired,
    /// The body changed since the version the save is based on.
    BodyConflict,
    /// The Block does not exist.
    BlockNotFound,
    /// The Block, or one of its ancestors, is in the trash.
    BlockInTrash,
    /// A reference item owns no body to save.
    ReferenceItem,
    /// The request ID was already used for another operation.
    RequestReused,
    /// A body or heading exceeds `MAX_BODY_BYTES`.
    BodyTooLarge,
    /// Reading or writing the workspace failed; nothing changed.
    Storage,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorDto {
    pub kind: ErrorKind,
    pub message: String,
    /// The logical ID of the Block the error is about, otherwise `null`.
    pub block_id: Option<String>,
}

impl ErrorDto {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            block_id: None,
        }
    }

    fn about(kind: ErrorKind, block: &BlockId, message: &str) -> Self {
        Self {
            block_id: Some(block.to_string()),
            ..Self::new(kind, message)
        }
    }

    /// The validation detail goes to the log only.
    pub fn invalid_request(detail: &str) -> Self {
        tracing::debug!(detail, "refused an invalid request");
        Self::new(ErrorKind::InvalidRequest, "要求の形式が正しくありません。")
    }

    pub fn storage() -> Self {
        Self::new(
            ErrorKind::Storage,
            "ワークスペースの読み書きに失敗しました。",
        )
    }

    pub fn busy() -> Self {
        Self::new(
            ErrorKind::Busy,
            "保存中のため読み込めませんでした。保存の完了後に再読込してください。",
        )
    }

    pub fn recovery_required() -> Self {
        Self::new(
            ErrorKind::RecoveryRequired,
            "ワークスペースを開き直す必要があります。再読込してください。",
        )
    }

    pub fn body_too_large(block_id: &str) -> Self {
        Self {
            block_id: Some(block_id.to_owned()),
            ..Self::new(
                ErrorKind::BodyTooLarge,
                format!("本文が上限（{MAX_BODY_BYTES} bytes）を超えています。"),
            )
        }
    }
}

/// Maps a refusal of the coordinator. The caller logs the cause.
impl From<&CommandError> for ErrorDto {
    fn from(error: &CommandError) -> Self {
        match error {
            CommandError::PersistPending => Self::new(
                ErrorKind::PersistPending,
                "保存が完了していない変更があります。保存を再試行してください。",
            ),
            CommandError::Persist(_) => Self::new(
                ErrorKind::PersistFailed,
                "変更を保存できませんでした。保存を再試行してください。",
            ),
            CommandError::NothingToRetry => Self::new(
                ErrorKind::NothingToRetry,
                "再試行が必要な保存はありません。",
            ),
            CommandError::RecoveryRequired => Self::recovery_required(),
            CommandError::RequestReused(_) => Self::new(
                ErrorKind::RequestReused,
                "同じ要求IDが別の操作に使われています。",
            ),
            CommandError::Plan(PlanError::BodyConflict(id)) => Self::about(
                ErrorKind::BodyConflict,
                id,
                "他の操作で本文が変わりました。",
            ),
            CommandError::Plan(PlanError::UnknownBlock(id)) => Self::about(
                ErrorKind::BlockNotFound,
                id,
                "このメモは存在しないため保存できません。",
            ),
            CommandError::Plan(PlanError::Trashed(id)) => Self::about(
                ErrorKind::BlockInTrash,
                id,
                "このメモはゴミ箱内にあるため保存できません。",
            ),
            CommandError::Plan(PlanError::NoBody(id)) => Self::about(
                ErrorKind::ReferenceItem,
                id,
                "参照項目の本文は直接編集できません。",
            ),
            CommandError::Store(_) | CommandError::Plan(PlanError::DuplicateBlock(_)) => {
                Self::storage()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use radiora_core::app::{RequestId, StoreFailure};
    use serde_json::json;

    /// The kinds shared with the frontend schema (`vitest/v3/block_body_dto.test.ts`).
    #[test]
    fn error_kinds_match_the_recorded_contract() {
        let contract: serde_json::Value =
            serde_json::from_str(include_str!("../contract/block_body_write.json")).expect("json");
        let kinds = [
            ErrorKind::InvalidRequest,
            ErrorKind::WorkspaceUnavailable,
            ErrorKind::Busy,
            ErrorKind::PersistPending,
            ErrorKind::PersistFailed,
            ErrorKind::NothingToRetry,
            ErrorKind::RecoveryRequired,
            ErrorKind::BodyConflict,
            ErrorKind::BlockNotFound,
            ErrorKind::BlockInTrash,
            ErrorKind::ReferenceItem,
            ErrorKind::RequestReused,
            ErrorKind::BodyTooLarge,
            ErrorKind::Storage,
        ];
        assert_eq!(
            serde_json::to_value(kinds).expect("json"),
            contract["errorKinds"]
        );
    }

    #[test]
    fn refusals_map_to_their_kind_and_name_their_block() {
        const BLOCK: &str = "0190a6e0-0000-7000-8000-000000000001";
        let id: BlockId = BLOCK.parse().expect("fixed UUIDv7");
        let failure = || StoreFailure::new(std::io::Error::other("disk"));
        let cases = [
            (CommandError::PersistPending, ErrorKind::PersistPending),
            (CommandError::Persist(failure()), ErrorKind::PersistFailed),
            (CommandError::NothingToRetry, ErrorKind::NothingToRetry),
            (CommandError::RecoveryRequired, ErrorKind::RecoveryRequired),
            (CommandError::Store(failure()), ErrorKind::Storage),
            (
                CommandError::RequestReused(RequestId::new(id.as_uuid())),
                ErrorKind::RequestReused,
            ),
        ];
        for (error, kind) in cases {
            let dto = ErrorDto::from(&error);
            assert_eq!((dto.kind, dto.block_id), (kind, None));
        }
        let about_a_block = [
            (PlanError::BodyConflict(id), ErrorKind::BodyConflict),
            (PlanError::UnknownBlock(id), ErrorKind::BlockNotFound),
            (PlanError::Trashed(id), ErrorKind::BlockInTrash),
            (PlanError::NoBody(id), ErrorKind::ReferenceItem),
        ];
        for (error, kind) in about_a_block {
            let dto = ErrorDto::from(&CommandError::Plan(error));
            assert_eq!((dto.kind, dto.block_id.as_deref()), (kind, Some(BLOCK)));
        }
    }

    #[test]
    fn storage_details_never_leave_the_process() {
        let cause = std::io::Error::other("SELECT * FROM updates at C:\\data\\workspace.db");
        let storage = ErrorDto::from(&CommandError::Store(StoreFailure::new(cause)));
        assert_eq!(
            serde_json::to_value(&storage).expect("json"),
            json!({
                "kind": "storage",
                "message": "ワークスペースの読み書きに失敗しました。",
                "blockId": null
            })
        );
    }
}
