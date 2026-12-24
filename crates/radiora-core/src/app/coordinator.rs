//! Application coordinator: the single writer of the workspace document. It owns the
//! request protocol and the save phase, plans with pure rules, and drives the
//! document port. Success is returned only after the change is durable.

use super::command::{Fingerprint, Request, RequestId};
use super::planner::{PlanError, plan};
use super::port::{ApplyFailure, DocumentStore, Durable, StoreFailure};
use super::view::{BodyVersion, WorkspaceView};
use crate::model::BlockId;

/// Result of a mutation request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub request: RequestId,
    /// The Block the request was about.
    pub block: BlockId,
    /// The durable version after the request.
    pub version: u64,
    /// The version of the Block's body right after the request. A replay returns the recorded
    /// one, so that an edit made in between still shows up as a conflict.
    pub body: BodyVersion,
    /// `true` when the request had already been made durable and this is its recorded result.
    pub replayed: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum CommandError {
    #[error(transparent)]
    Plan(#[from] PlanError),
    #[error("request {0} was already used for a different operation")]
    RequestReused(RequestId),
    #[error("an applied change awaits persistence; retry it first")]
    PersistPending,
    #[error("the workspace needs to be reopened after an incomplete change")]
    RecoveryRequired,
    #[error("no applied change awaits persistence")]
    NothingToRetry,
    /// The change is applied but not durable; the coordinator is now dirty.
    #[error("persisting the applied change failed; retry before other operations: {0}")]
    Persist(#[source] StoreFailure),
    /// A read or a refused write failed; nothing changed.
    #[error("workspace storage failed: {0}")]
    Store(#[source] StoreFailure),
}

/// Save phase. Only `Ready` publishes reads and accepts new requests.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Phase {
    Ready,
    /// Applied in memory, not durable yet.
    Dirty(Pending),
    /// The document may hold part of a change; reopen to recover.
    RecoveryRequired,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Pending {
    request: RequestId,
    block: BlockId,
    fingerprint: Fingerprint,
}

impl Pending {
    fn saved(&self, durable: Durable, replayed: bool) -> Saved {
        Saved {
            request: self.request,
            block: self.block,
            version: durable.version,
            body: durable.body,
            replayed,
        }
    }
}

pub struct DocumentCoordinator<S> {
    store: S,
    phase: Phase,
}

impl<S: DocumentStore> DocumentCoordinator<S> {
    /// Takes ownership of an opened store; a freshly opened store has nothing pending.
    pub fn new(store: S) -> Self {
        Self {
            store,
            phase: Phase::Ready,
        }
    }

    /// The last durable version.
    pub fn version(&self) -> u64 {
        self.store.durable_version()
    }

    /// `true` while an applied change awaits `retry`.
    pub fn is_dirty(&self) -> bool {
        matches!(self.phase, Phase::Dirty(_))
    }

    /// `false` while a change awaits persistence or the workspace must be reopened.
    pub fn is_ready(&self) -> bool {
        self.phase == Phase::Ready
    }

    /// The committed read model; refused unless `Ready`, so unsaved values are never published.
    pub fn view(&self) -> Result<WorkspaceView, CommandError> {
        self.ensure_ready()?;
        self.store.committed_view().map_err(CommandError::Store)
    }

    /// Runs one request. A resent request is recognised before its preconditions are checked,
    /// so resending a saved request is never reported as a conflict.
    pub fn execute(&mut self, request: Request) -> Result<Saved, CommandError> {
        let current = Pending {
            request: request.id,
            block: request.command.target(),
            fingerprint: request.fingerprint(),
        };
        match &self.phase {
            Phase::Ready => {}
            Phase::Dirty(pending) if pending.request == current.request => {
                if *pending != current {
                    return Err(CommandError::RequestReused(request.id));
                }
                return self.retry();
            }
            Phase::Dirty(_) => return Err(CommandError::PersistPending),
            Phase::RecoveryRequired => return Err(CommandError::RecoveryRequired),
        }
        if let Some(receipt) = self
            .store
            .receipt(request.id, &current.fingerprint)
            .map_err(CommandError::Store)?
        {
            if !receipt.matches {
                return Err(CommandError::RequestReused(request.id));
            }
            return Ok(current.saved(receipt.durable, true));
        }
        let presence = self
            .store
            .presence(current.block)
            .map_err(CommandError::Store)?;
        let change = plan(&request.command, presence)?;
        match self.store.apply(request.id, &current.fingerprint, &change) {
            Ok(durable) => Ok(current.saved(durable, false)),
            Err(ApplyFailure::NotApplied(failure)) => Err(CommandError::Store(failure)),
            Err(ApplyFailure::Partial(failure)) => {
                self.phase = Phase::RecoveryRequired;
                Err(CommandError::Store(failure))
            }
            Err(ApplyFailure::NotDurable(failure)) => {
                self.phase = Phase::Dirty(current);
                Err(CommandError::Persist(failure))
            }
        }
    }

    /// Persists the pending change, or settles it from its receipt when an earlier attempt
    /// committed although its result was lost. Never reapplies the change.
    pub fn retry(&mut self) -> Result<Saved, CommandError> {
        let Phase::Dirty(pending) = self.phase.clone() else {
            return Err(CommandError::NothingToRetry);
        };
        let receipt = self
            .store
            .receipt(pending.request, &pending.fingerprint)
            .map_err(CommandError::Persist)?;
        let saved = match receipt {
            Some(receipt) if receipt.matches => {
                self.store
                    .acknowledge_durable(receipt.durable.version)
                    .map_err(CommandError::Persist)?;
                pending.saved(receipt.durable, true)
            }
            // A receipt for another operation under the pending ID cannot be settled safely.
            Some(_) => {
                self.phase = Phase::RecoveryRequired;
                return Err(CommandError::RequestReused(pending.request));
            }
            None => {
                let durable = self
                    .store
                    .persist_pending(pending.request, &pending.fingerprint)
                    .map_err(CommandError::Persist)?;
                pending.saved(durable, false)
            }
        };
        self.phase = Phase::Ready;
        Ok(saved)
    }

    fn ensure_ready(&self) -> Result<(), CommandError> {
        match self.phase {
            Phase::Ready => Ok(()),
            Phase::Dirty(_) => Err(CommandError::PersistPending),
            Phase::RecoveryRequired => Err(CommandError::RecoveryRequired),
        }
    }
}
