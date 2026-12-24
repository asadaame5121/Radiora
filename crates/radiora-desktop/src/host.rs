//! Opens the workspace for this process and shares its single writer with the commands.
//!
//! One process owns a workspace: an exclusive lock on `workspace.lock` next to the database
//! refuses a second instance before it opens SQLite. When the workspace cannot be opened the
//! app still starts and every command reports why. Paths stay in the logs.

use crate::error_dto::{ErrorDto, ErrorKind};
use radiora_core::app::{DocumentCoordinator, DocumentStore};
use radiora_infra::workspace::{WorkspaceError, WorkspaceStore};
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError as MutexTryLockError};

pub const DATABASE_FILE: &str = "workspace.db";
const LOCK_FILE: &str = "workspace.lock";

pub type Coordinator = DocumentCoordinator<WorkspaceStore>;

/// Why the workspace is not available.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    DataDirectory,
    AlreadyRunning,
    Incompatible,
    Unreadable,
}

impl Unavailable {
    fn message(self) -> &'static str {
        match self {
            Self::DataDirectory => "データの保存先を用意できませんでした。",
            Self::AlreadyRunning => "別のRadiora v3がこのワークスペースを開いています。",
            Self::Incompatible => {
                "このワークスペースは対応していない形式です（開発版データは互換を保証しません）。"
            }
            Self::Unreadable => "ワークスペースを開けませんでした。",
        }
    }

    fn to_error(self) -> ErrorDto {
        ErrorDto::new(ErrorKind::WorkspaceUnavailable, self.message())
    }
}

/// The open workspace of this process, or why it is not open.
pub struct Workspace {
    /// `None` when the data directory could not be resolved at startup.
    data_dir: Option<PathBuf>,
    /// Held from the first successful lock to the end of the process, also while reopening.
    lock: Option<File>,
    coordinator: Result<Coordinator, Unavailable>,
}

impl Workspace {
    fn unopened(data_dir: Option<PathBuf>) -> Self {
        Self {
            data_dir,
            lock: None,
            coordinator: Err(Unavailable::DataDirectory),
        }
    }

    pub fn coordinator(&self) -> Result<&Coordinator, ErrorDto> {
        self.coordinator
            .as_ref()
            .map_err(|reason| reason.to_error())
    }

    pub fn coordinator_mut(&mut self) -> Result<&mut Coordinator, ErrorDto> {
        self.coordinator
            .as_mut()
            .map_err(|reason| reason.to_error())
    }

    /// Opens the workspace again from its durable state, dropping a change that is applied but
    /// not durable. Keeps a workspace that has nothing pending unless `force` is set. Returns
    /// whether it was reopened.
    pub fn reopen(&mut self, force: bool) -> Result<bool, ErrorDto> {
        if !force && self.coordinator.as_ref().is_ok_and(|open| open.is_ready()) {
            return Ok(false);
        }
        // Opening creates a missing database, which would show an empty workspace here.
        let vanished = self.lock.is_some()
            && self
                .data_dir
                .as_ref()
                .is_some_and(|dir| !dir.join(DATABASE_FILE).exists());
        if vanished {
            tracing::error!("the workspace database is missing; not reopening");
            self.coordinator = Err(Unavailable::Unreadable);
        } else {
            self.open();
        }
        self.coordinator().map(|_| true)
    }

    fn open(&mut self) {
        // Closes the previous connection before the database is opened again.
        self.coordinator = Err(Unavailable::Unreadable);
        self.coordinator = self.try_open();
    }

    fn try_open(&mut self) -> Result<Coordinator, Unavailable> {
        let dir = self.data_dir.as_ref().ok_or(Unavailable::DataDirectory)?;
        fs::create_dir_all(dir).map_err(|error| {
            tracing::error!(%error, "could not create the data directory");
            Unavailable::DataDirectory
        })?;
        if self.lock.is_none() {
            self.lock = Some(lock(&dir.join(LOCK_FILE))?);
        }
        let store = WorkspaceStore::open(&dir.join(DATABASE_FILE)).map_err(|error| {
            tracing::error!(%error, "could not open the workspace");
            match error {
                WorkspaceError::SchemaMismatch { .. } | WorkspaceError::NotWorkspace(_) => {
                    Unavailable::Incompatible
                }
                _ => Unavailable::Unreadable,
            }
        })?;
        tracing::info!(version = store.durable_version(), "workspace opened");
        Ok(DocumentCoordinator::new(store))
    }
}

/// Tauri managed state: the workspace behind the lock that makes it a single writer.
pub struct WorkspaceHost(Arc<Mutex<Workspace>>);

impl WorkspaceHost {
    /// Opens (or creates) the workspace in `data_dir`.
    pub fn open(data_dir: &Path) -> Self {
        let mut workspace = Workspace::unopened(Some(data_dir.to_owned()));
        workspace.open();
        Self(Arc::new(Mutex::new(workspace)))
    }

    /// A host without a data directory; every command reports it as unavailable.
    pub fn without_data_dir() -> Self {
        Self(Arc::new(Mutex::new(Workspace::unopened(None))))
    }

    /// A handle for use on a blocking thread.
    pub fn handle(&self) -> Arc<Mutex<Workspace>> {
        self.0.clone()
    }
}

/// Takes the workspace for a read without waiting: while a write holds it the read is refused
/// as `busy`, so no read queues behind a save.
pub fn reader(handle: &Mutex<Workspace>) -> Result<MutexGuard<'_, Workspace>, ErrorDto> {
    handle.try_lock().map_err(|error| match error {
        MutexTryLockError::WouldBlock => ErrorDto::busy(),
        MutexTryLockError::Poisoned(_) => poisoned(),
    })
}

/// Takes the workspace for a write, waiting for a running one. A write holds the lock for one
/// attempt only, never while it waits for its next retry.
pub fn writer(handle: &Mutex<Workspace>) -> Result<MutexGuard<'_, Workspace>, ErrorDto> {
    handle.lock().map_err(|_| poisoned())
}

/// Reopens the workspace while holding the lock. After a panic mid-change the state in memory is
/// unknown, so it is always reopened then.
pub fn reopen(handle: &Mutex<Workspace>) -> Result<bool, ErrorDto> {
    let (mut workspace, was_poisoned) = match handle.lock() {
        Ok(workspace) => (workspace, false),
        Err(poison) => (poison.into_inner(), true),
    };
    let reopened = workspace.reopen(was_poisoned);
    handle.clear_poison();
    reopened
}

/// A command panicked mid-change while it held the workspace.
fn poisoned() -> ErrorDto {
    tracing::error!("the workspace was poisoned by a panic");
    ErrorDto::recovery_required()
}

fn lock(path: &Path) -> Result<File, Unavailable> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(|error| {
            tracing::error!(%error, "could not open the workspace lock file");
            Unavailable::DataDirectory
        })?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => {
            tracing::warn!("another process holds the workspace lock");
            Err(Unavailable::AlreadyRunning)
        }
        Err(TryLockError::Error(error)) => {
            tracing::error!(%error, "could not lock the workspace");
            Err(Unavailable::DataDirectory)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn availability(host: &WorkspaceHost) -> Result<(), ErrorDto> {
        reader(&host.handle())?.coordinator().map(|_| ())
    }

    #[test]
    fn a_second_host_on_the_same_directory_is_refused() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let first = WorkspaceHost::open(dir.path());
        assert!(availability(&first).is_ok());
        let second = WorkspaceHost::open(dir.path());
        let error = availability(&second).expect_err("refused");
        assert_eq!(error.kind, ErrorKind::WorkspaceUnavailable);
        assert!(!error.message.contains(&dir.path().display().to_string()));
        assert!(reopen(&second.handle()).is_err(), "still locked");
        drop(first);
        assert_eq!(reopen(&second.handle()), Ok(true));
        assert!(availability(&second).is_ok());
    }

    #[test]
    fn an_incompatible_database_leaves_the_host_unavailable() {
        let dir = tempfile::tempdir().expect("temporary directory");
        fs::write(dir.path().join(DATABASE_FILE), b"not a database").expect("write");
        let host = WorkspaceHost::open(dir.path());
        let error = availability(&host).expect_err("unavailable");
        assert_eq!(error.kind, ErrorKind::WorkspaceUnavailable);
    }

    #[test]
    fn a_workspace_with_nothing_pending_is_kept_open() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let host = WorkspaceHost::open(dir.path());
        assert_eq!(reopen(&host.handle()), Ok(false));
    }

    #[test]
    fn a_panic_while_writing_requires_reopening_and_is_cleared_by_it() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let host = WorkspaceHost::open(dir.path());
        let handle = host.handle();
        let writing = handle.clone();
        let panicked = std::thread::spawn(move || {
            let _guard = writing.lock().expect("writer");
            panic!("injected panic while writing");
        })
        .join();
        assert!(panicked.is_err());
        for refused in [reader(&handle).err(), writer(&handle).err()] {
            assert_eq!(refused.expect("poisoned").kind, ErrorKind::RecoveryRequired);
        }
        assert_eq!(reopen(&handle), Ok(true));
        assert!(availability(&host).is_ok());
    }
}
