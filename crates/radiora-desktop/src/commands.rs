//! Tauri commands: validation at the boundary, then the workspace on a blocking thread.
//! No domain logic lives here. Names are listed in `command_names.rs`.

use crate::dto::{ReadSavedWorkspaceRequest, SavedWorkspaceDto, parse_request};
use crate::error_dto::ErrorDto;
use crate::host::{Workspace, WorkspaceHost, reader, reopen};
use crate::saving::{retry_pending, save_with_retry};
use crate::write_dto::{EmptyRequest, ReopenedDto, SavedBodyDto, parse_save};
use serde_json::Value;
use std::sync::Mutex;
use tauri::State;

/// Returns the saved (durable) read model. Never returns unsaved values and never waits for
/// a running save: it answers `busy`, `persist_pending` or `recovery_required` instead.
#[tauri::command]
pub async fn read_saved_workspace(
    host: State<'_, WorkspaceHost>,
    request: Option<Value>,
) -> Result<SavedWorkspaceDto, ErrorDto> {
    let ReadSavedWorkspaceRequest {} = parse_request(request)?;
    blocking(&host, read_saved).await
}

/// Saves the body of one Block written against `baseBodyVersion`. Answers only once the change is
/// durable; a failing save is retried here before it is reported.
#[tauri::command]
pub async fn save_block_body(
    host: State<'_, WorkspaceHost>,
    request: Option<Value>,
) -> Result<SavedBodyDto, ErrorDto> {
    let request = parse_save(request)?;
    blocking(&host, move |workspace| {
        save_with_retry(workspace, &request, std::thread::sleep)
    })
    .await
}

/// Tries once more to make the applied change durable. Never applies anything again.
#[tauri::command]
pub async fn retry_pending_save(
    host: State<'_, WorkspaceHost>,
    request: Option<Value>,
) -> Result<SavedBodyDto, ErrorDto> {
    let EmptyRequest {} = parse_request(request)?;
    blocking(&host, retry_pending).await
}

/// Opens the workspace again from its durable state when a change is pending or it is broken.
#[tauri::command]
pub async fn reopen_workspace(
    host: State<'_, WorkspaceHost>,
    request: Option<Value>,
) -> Result<ReopenedDto, ErrorDto> {
    let EmptyRequest {} = parse_request(request)?;
    blocking(&host, |workspace| {
        reopen(workspace).map(|reopened| ReopenedDto { reopened })
    })
    .await
}

/// Runs `work` on a blocking thread: SQLite I/O and the writer lock are synchronous.
async fn blocking<T: Send + 'static>(
    host: &WorkspaceHost,
    work: impl FnOnce(&Mutex<Workspace>) -> Result<T, ErrorDto> + Send + 'static,
) -> Result<T, ErrorDto> {
    let handle = host.handle();
    tauri::async_runtime::spawn_blocking(move || work(&handle))
        .await
        .map_err(|error| {
            tracing::error!(%error, "a workspace command did not complete");
            ErrorDto::storage()
        })?
}

/// The body of `read_saved_workspace`, callable without a Tauri runtime.
pub(crate) fn read_saved(handle: &Mutex<Workspace>) -> Result<SavedWorkspaceDto, ErrorDto> {
    let workspace = reader(handle)?;
    let view = workspace.coordinator()?.view().map_err(|error| {
        tracing::warn!(%error, "the saved read model was refused");
        ErrorDto::from(&error)
    })?;
    SavedWorkspaceDto::try_from(view)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error_dto::ErrorKind;
    use crate::host::DATABASE_FILE;
    use radiora_infra::workspace::fixture::{bodies, representative};
    use serde_json::{Value, json};

    fn rows(topic: &Value) -> &Vec<Value> {
        topic["blocks"].as_array().expect("blocks")
    }

    #[test]
    fn the_representative_fixture_reads_through_the_command() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let ids = representative(&dir.path().join(DATABASE_FILE)).expect("fixture");
        let host = WorkspaceHost::open(dir.path());
        let handle = host.handle();
        let dto = read_saved(&handle).expect("read");
        let json = serde_json::to_value(&dto).expect("json");

        assert_eq!(json["generation"], json!(0));
        let topics = json["topics"].as_array().expect("topics");
        assert_eq!(topics.len(), 2, "the trashed Topic is left out");

        let first = rows(&topics[0]);
        let outline: Vec<_> = first
            .iter()
            .map(|row| (row["id"].clone(), row["depth"].clone(), row["kind"].clone()))
            .collect();
        assert_eq!(
            outline,
            vec![
                (json!(ids.first.to_string()), json!(0), json!("block")),
                (json!(ids.combining.to_string()), json!(1), json!("block")),
                (json!(ids.crlf.to_string()), json!(2), json!("block")),
                (
                    json!(ids.live_reference.to_string()),
                    json!(1),
                    json!("reference")
                ),
                (
                    json!(ids.reference_child.to_string()),
                    json!(2),
                    json!("block")
                ),
            ]
        );
        assert_eq!(first[0]["parentId"], Value::Null);
        assert_eq!(first[2]["parentId"], json!(ids.combining.to_string()));
        assert_eq!(first[0]["body"], json!(bodies::FIRST));
        assert_eq!(first[1]["body"], json!(bodies::COMBINING));
        assert_eq!(first[2]["body"], json!(bodies::CRLF));
        let live = &first[3];
        assert_eq!(live["heading"], json!(bodies::HEADING));
        assert_eq!(live["target"]["id"], json!(ids.combining.to_string()));
        assert_eq!(live["target"]["state"], json!("live"));
        assert_eq!(live["target"]["body"], json!(bodies::COMBINING));
        assert_eq!(live["target"]["bodyVersion"], first[1]["bodyVersion"]);
        assert!(live.get("body").is_none(), "a reference item owns no body");

        let second = rows(&topics[1]);
        let targets: Vec<_> = second[1..]
            .iter()
            .map(|row| (row["target"]["id"].clone(), row["target"]["state"].clone()))
            .collect();
        assert_eq!(
            targets,
            vec![
                (json!(ids.trashed.to_string()), json!("trashed")),
                (json!(ids.unknown.to_string()), json!("missing")),
                (json!(ids.purged.to_string()), json!("missing")),
            ]
        );
        for row in &second[1..] {
            assert!(
                row["target"].get("body").is_none(),
                "no body without a live target"
            );
        }
    }

    /// The payload holds logical IDs, bodies and opaque versions only.
    #[test]
    fn the_payload_exposes_no_internal_identifier_or_path() {
        let dir = tempfile::tempdir().expect("temporary directory");
        representative(&dir.path().join(DATABASE_FILE)).expect("fixture");
        let host = WorkspaceHost::open(dir.path());
        let handle = host.handle();
        let text = serde_json::to_string(&read_saved(&handle).expect("read")).expect("json");
        let dir_text = dir.path().display().to_string();
        for leak in [
            "cid:",
            "Text",
            "@",
            "SELECT",
            "workspace.db",
            dir_text.as_str(),
        ] {
            assert!(!text.contains(leak), "the payload contains {leak:?}");
        }
        let json: Value = serde_json::from_str(&text).expect("json");
        for topic in json["topics"].as_array().expect("topics") {
            for row in rows(topic) {
                let mut keys: Vec<_> = row.as_object().expect("row").keys().cloned().collect();
                keys.sort();
                let expected: &[&str] = if row["kind"] == "block" {
                    &["body", "bodyVersion", "depth", "id", "kind", "parentId"]
                } else {
                    &["depth", "heading", "id", "kind", "parentId", "target"]
                };
                assert_eq!(keys, expected);
            }
        }
    }

    #[test]
    fn a_read_during_a_write_is_refused_instead_of_waiting() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let host = WorkspaceHost::open(dir.path());
        let handle = host.handle();
        let writing = handle.lock().expect("hold the writer");
        assert_eq!(read_saved(&handle).expect_err("busy").kind, ErrorKind::Busy);
        drop(writing);
        assert!(read_saved(&handle).is_ok());
    }

    #[test]
    fn an_unavailable_workspace_reports_its_kind() {
        let host = WorkspaceHost::without_data_dir();
        assert_eq!(
            read_saved(&host.handle()).expect_err("unavailable").kind,
            ErrorKind::WorkspaceUnavailable
        );
    }
}
