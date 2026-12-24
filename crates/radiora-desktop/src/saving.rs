//! The save policy of the desktop host (#419): when making an applied change durable fails, the
//! same request is sent again after 0.5, 1 and 2 seconds before the failure is reported.
//!
//! The coordinator recognises the resent request, so it retries the persistence only and never
//! applies the change twice. The writer lock is free while waiting: other writes and reads are
//! answered with `persist_pending`, and a manual retry or a reopen may settle the change first;
//! the resent request then finds its receipt or applies once to the reopened document.

use crate::error_dto::ErrorDto;
use crate::host::{Workspace, writer};
use crate::write_dto::SavedBodyDto;
use radiora_core::app::{CommandError, Request, Saved};
use std::sync::Mutex;
use std::time::Duration;

const RETRY_DELAYS: [Duration; 3] = [
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
];

/// Saves `request`, retrying a failed persistence. `wait` blocks between the attempts.
pub fn save_with_retry(
    handle: &Mutex<Workspace>,
    request: &Request,
    wait: impl Fn(Duration),
) -> Result<SavedBodyDto, ErrorDto> {
    let attempt = || -> Result<Result<Saved, CommandError>, ErrorDto> {
        Ok(writer(handle)?.coordinator_mut()?.execute(request.clone()))
    };
    let mut outcome = attempt()?;
    for delay in RETRY_DELAYS {
        if !matches!(outcome, Err(CommandError::Persist(_))) {
            break;
        }
        wait(delay);
        outcome = attempt()?;
    }
    answer(outcome)
}

/// One more attempt to make the pending change durable.
pub fn retry_pending(handle: &Mutex<Workspace>) -> Result<SavedBodyDto, ErrorDto> {
    let outcome = writer(handle)?.coordinator_mut()?.retry();
    answer(outcome)
}

fn answer(outcome: Result<Saved, CommandError>) -> Result<SavedBodyDto, ErrorDto> {
    match outcome {
        Ok(saved) => SavedBodyDto::try_from(saved),
        Err(error) => {
            match error {
                CommandError::Persist(_)
                | CommandError::Store(_)
                | CommandError::RecoveryRequired => {
                    tracing::warn!(%error, "saving a body failed");
                }
                _ => tracing::debug!(%error, "a body save was refused"),
            }
            Err(ErrorDto::from(&error))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::read_saved;
    use crate::dto::BlockContentDto;
    use crate::error_dto::ErrorKind;
    use crate::host::{DATABASE_FILE, WorkspaceHost, reopen};
    use radiora_core::app::{BodyVersion, DocumentCommand, RequestId};
    use radiora_core::model::BlockId;
    use radiora_infra::workspace::fixture::{
        Representative, representative, set_unopenable, set_write_failure,
    };
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::sync::Arc;
    use uuid::Uuid;

    struct Setup {
        ids: Representative,
        handle: Arc<Mutex<Workspace>>,
        database: PathBuf,
        _dir: tempfile::TempDir,
    }

    fn setup() -> Setup {
        let dir = tempfile::tempdir().expect("temporary directory");
        let database = dir.path().join(DATABASE_FILE);
        let ids = representative(&database).expect("fixture");
        Setup {
            ids,
            handle: WorkspaceHost::open(dir.path()).handle(),
            database,
            _dir: dir,
        }
    }

    impl Setup {
        /// The saved body and version of `id`, as `read_saved_workspace` answers.
        fn saved(&self, id: BlockId) -> (String, String) {
            let workspace = read_saved(&self.handle).expect("read");
            workspace
                .topics
                .into_iter()
                .flat_map(|topic| topic.blocks)
                .find(|row| row.id == id.to_string())
                .and_then(|row| match row.content {
                    BlockContentDto::Block { body, body_version } => Some((body, body_version)),
                    BlockContentDto::Reference { .. } => None,
                })
                .expect("a Block with a body")
        }

        fn edit(&self, id: BlockId, body: &str) -> Request {
            Request {
                id: RequestId::new(Uuid::now_v7()),
                command: DocumentCommand::UpdateBody {
                    id,
                    base: BodyVersion::new(self.saved(id).1),
                    body: body.into(),
                },
            }
        }

        fn fail_writes(&self, enabled: bool) {
            set_write_failure(&self.database, enabled).expect("toggle the write failure");
        }
    }

    fn no_wait(_: Duration) {
        panic!("no retry expected");
    }

    #[test]
    fn a_saved_body_is_read_back_with_the_answered_version() {
        let s = setup();
        let answer =
            save_with_retry(&s.handle, &s.edit(s.ids.crlf, "編集\r\n🌱"), no_wait).expect("save");
        assert_eq!(answer.block_id, s.ids.crlf.to_string());
        assert_eq!((answer.generation, answer.replayed), (1, false));
        assert_eq!(
            s.saved(s.ids.crlf),
            ("編集\r\n🌱".to_owned(), answer.body_version)
        );
    }

    #[test]
    fn a_failing_save_is_retried_three_times_and_then_blocks_reads_and_writes() {
        let s = setup();
        let request = s.edit(s.ids.first, "未保存");
        let other = s.edit(s.ids.second, "別のBlock");
        s.fail_writes(true);
        let waits = RefCell::new(Vec::new());
        let error = save_with_retry(&s.handle, &request, |delay| {
            waits.borrow_mut().push(delay);
            // The writer is free while waiting, and nothing unsaved is published.
            assert_eq!(
                read_saved(&s.handle).expect_err("withheld").kind,
                ErrorKind::PersistPending
            );
        })
        .expect_err("still failing");
        assert_eq!(error.kind, ErrorKind::PersistFailed);
        assert_eq!(waits.into_inner(), RETRY_DELAYS);

        let refused = save_with_retry(&s.handle, &other, no_wait).expect_err("stopped");
        assert_eq!(refused.kind, ErrorKind::PersistPending);
        let retried = retry_pending(&s.handle).expect_err("still failing");
        assert_eq!(retried.kind, ErrorKind::PersistFailed);

        s.fail_writes(false);
        let saved = retry_pending(&s.handle).expect("retry");
        assert_eq!(saved.request_id, request.id.to_string());
        assert_eq!(saved.generation, 1, "one update was appended");
        assert_eq!(s.saved(s.ids.first).0, "未保存");
        assert_eq!(
            retry_pending(&s.handle).expect_err("settled").kind,
            ErrorKind::NothingToRetry
        );
        save_with_retry(&s.handle, &other, no_wait).expect("writes resume");
    }

    #[test]
    fn a_save_that_recovers_during_the_retries_succeeds_once() {
        let s = setup();
        let request = s.edit(s.ids.first, "回復");
        s.fail_writes(true);
        let waits = RefCell::new(0);
        let saved = save_with_retry(&s.handle, &request, |_| {
            *waits.borrow_mut() += 1;
            if *waits.borrow() == 2 {
                s.fail_writes(false);
            }
        })
        .expect("recovered");
        assert_eq!(waits.into_inner(), 2);
        assert_eq!((saved.generation, saved.replayed), (1, false));
        // The lost response: the same request again is answered from its receipt.
        let resent = save_with_retry(&s.handle, &request, no_wait).expect("resend");
        assert!(resent.replayed);
        assert_eq!(resent.body_version, saved.body_version);
        assert_eq!(resent.generation, 1);
    }

    #[test]
    fn a_manual_retry_or_a_reopen_during_the_wait_still_saves_once() {
        for reopen_instead in [false, true] {
            let s = setup();
            let request = s.edit(s.ids.first, "一度だけ");
            s.fail_writes(true);
            let saved = save_with_retry(&s.handle, &request, |_| {
                s.fail_writes(false);
                if reopen_instead {
                    assert_eq!(reopen(&s.handle), Ok(true));
                } else {
                    retry_pending(&s.handle).expect("manual retry");
                }
            })
            .expect("settled");
            assert_eq!(saved.generation, 1);
            assert_eq!(saved.replayed, !reopen_instead);
            assert_eq!(s.saved(s.ids.first).0, "一度だけ");
        }
    }

    #[test]
    fn reopening_drops_the_unsaved_change_and_its_request_can_be_sent_again() {
        let s = setup();
        let before = s.saved(s.ids.first);
        let request = s.edit(s.ids.first, "未耐久");
        s.fail_writes(true);
        save_with_retry(&s.handle, &request, |_| ()).expect_err("failing");
        assert_eq!(reopen(&s.handle), Ok(true));
        assert_eq!(s.saved(s.ids.first), before, "only durable state is shown");

        s.fail_writes(false);
        let saved = save_with_retry(&s.handle, &request, no_wait).expect("resend");
        assert_eq!((saved.generation, saved.replayed), (1, false));
        assert_eq!(s.saved(s.ids.first).0, "未耐久");
    }

    #[test]
    fn a_failed_reopen_reports_the_workspace_unavailable_until_it_opens() {
        let s = setup();
        let request = s.edit(s.ids.first, "未耐久");
        s.fail_writes(true);
        save_with_retry(&s.handle, &request, |_| ()).expect_err("failing");
        s.fail_writes(false);
        set_unopenable(&s.database, true).expect("make it unopenable");
        for error in [
            reopen(&s.handle).expect_err("refused"),
            read_saved(&s.handle).expect_err("closed"),
            save_with_retry(&s.handle, &request, no_wait).expect_err("closed"),
        ] {
            assert_eq!(error.kind, ErrorKind::WorkspaceUnavailable);
        }
        set_unopenable(&s.database, false).expect("make it openable");
        assert_eq!(reopen(&s.handle), Ok(true));
        save_with_retry(&s.handle, &request, no_wait).expect("resend");
        assert_eq!(s.saved(s.ids.first).0, "未耐久");
    }

    #[test]
    fn a_write_waits_for_a_running_write() {
        let s = setup();
        let request = s.edit(s.ids.first, "待って保存");
        let running = s.handle.lock().expect("a running write");
        let handle = s.handle.clone();
        let waiting =
            std::thread::spawn(move || save_with_retry(&handle, &request, no_wait).is_ok());
        assert!(!waiting.is_finished());
        drop(running);
        assert!(waiting.join().expect("the waiting write"));
    }

    #[test]
    fn a_conflict_and_a_trashed_block_are_refused_without_a_retry() {
        let s = setup();
        let stale = s.edit(s.ids.first, "古い編集");
        save_with_retry(&s.handle, &s.edit(s.ids.first, "新しい編集"), no_wait).expect("save");
        let conflict = save_with_retry(&s.handle, &stale, no_wait).expect_err("conflict");
        assert_eq!(conflict.kind, ErrorKind::BodyConflict);
        assert_eq!(s.saved(s.ids.first).0, "新しい編集");

        let trashed = Request {
            id: RequestId::new(Uuid::now_v7()),
            command: DocumentCommand::UpdateBody {
                id: s.ids.trashed_child,
                base: BodyVersion::new("any"),
                body: "x".into(),
            },
        };
        let error = save_with_retry(&s.handle, &trashed, no_wait).expect_err("in the trash");
        assert_eq!(error.kind, ErrorKind::BlockInTrash);
    }
}
