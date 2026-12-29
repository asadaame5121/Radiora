//! V01 for the application layer (docs/design/v3-verification-plan.md):
//! P — the pure planner; S — a state-machine PBT of `DocumentCoordinator` over a controllable
//! port that injects save failures, lost commit results, partial applies and reopening.
//!
//! The fake port is a small reference model (maps only); it never calls Loro or SQLite.

use proptest::prelude::*;
use radiora_core::app::{
    ApplyFailure, BlockContent, BlockPresence, BlockView, BodyVersion, BodyView, CommandError,
    DocumentChange, DocumentCommand, DocumentCoordinator, DocumentStore, Durable, Fingerprint,
    PlanError, Receipt, Request, RequestId, Saved, StoreFailure, TopicView, WorkspaceView, plan,
};
use radiora_core::model::BlockId;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use uuid::Uuid;

fn block(n: u8) -> BlockId {
    format!("0190a6e0-0000-7000-8000-0000000000{n:02x}")
        .parse()
        .expect("fixed UUIDv7")
}

fn version(token: &str) -> BodyVersion {
    BodyVersion::new(token)
}

// ---- P: planner -------------------------------------------------------------------------

#[test]
fn create_document_is_planned_only_for_an_unused_id() {
    let id = block(1);
    let command = DocumentCommand::CreateDocument { id };
    assert_eq!(
        plan(&command, None),
        Ok(DocumentChange::CreateDocument { id })
    );
    for taken in [
        BlockPresence::Body(version("v")),
        BlockPresence::Reference,
        BlockPresence::Trashed,
        BlockPresence::Retired,
    ] {
        assert_eq!(
            plan(&command, Some(taken)),
            Err(PlanError::DuplicateBlock(id))
        );
    }
}

#[test]
fn update_body_is_planned_only_for_a_live_body_at_the_version_it_is_based_on() {
    let id = block(2);
    let command = DocumentCommand::UpdateBody {
        id,
        base: version("v1"),
        body: "本文".into(),
    };
    let planned = |presence| plan(&command, presence);
    assert_eq!(
        planned(Some(BlockPresence::Body(version("v1")))),
        Ok(DocumentChange::SetBody {
            id,
            body: "本文".into()
        })
    );
    for (presence, refused) in [
        (
            Some(BlockPresence::Body(version("v2"))),
            PlanError::BodyConflict(id),
        ),
        (Some(BlockPresence::Reference), PlanError::NoBody(id)),
        (Some(BlockPresence::Trashed), PlanError::Trashed(id)),
        (Some(BlockPresence::Retired), PlanError::UnknownBlock(id)),
        (None, PlanError::UnknownBlock(id)),
    ] {
        assert_eq!(planned(presence), Err(refused));
    }
}

#[test]
fn fingerprints_distinguish_every_field() {
    let fingerprint = |command| {
        Request {
            id: RequestId::new(Uuid::nil()),
            command,
        }
        .fingerprint()
    };
    let edit = |n: u8, base: &str, body: &str| {
        fingerprint(DocumentCommand::UpdateBody {
            id: block(n),
            base: version(base),
            body: body.into(),
        })
    };
    let a = edit(1, "v1", "ab");
    assert_eq!(a, edit(1, "v1", "ab"));
    assert_ne!(a, edit(2, "v1", "ab"));
    assert_ne!(a, edit(1, "v2", "ab"));
    assert_ne!(a, edit(1, "v1", "abc"));
    assert_ne!(a, edit(1, "v1a", "b"));
    assert_ne!(
        a,
        fingerprint(DocumentCommand::CreateDocument { id: block(1) })
    );
}

// ---- S: coordinator state machine ---------------------------------------------------------

/// What the port does on the next write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    /// The write fails before anything is durable.
    BeforeCommit,
    /// The write commits, but the caller sees a failure (lost result).
    AfterCommit,
    /// The in-memory change stops part-way (apply only).
    Partial,
}

/// A body with the number of its version. Numbers come from `Model::issued`, never twice.
type Body = (String, u64);

fn token(body: &Body) -> BodyVersion {
    BodyVersion::new(format!("v{}", body.1))
}

#[derive(Debug, Default)]
struct Model {
    memory: BTreeMap<BlockId, Body>,
    durable: BTreeMap<BlockId, Body>,
    issued: u64,
    version: u64,
    receipts: HashMap<RequestId, (Fingerprint, Durable)>,
    /// The Block of the applied change that is not acknowledged as durable yet.
    pending: Option<BlockId>,
    broken: bool,
    /// Applications to the in-memory document since it was last opened.
    applied: HashMap<RequestId, u32>,
    /// Durable commits per request over the whole run.
    committed: HashMap<RequestId, u32>,
    fault: Option<Fault>,
}

impl Model {
    fn take_fault(&mut self) -> Fault {
        self.fault.take().unwrap_or(Fault::None)
    }

    fn set_body(&mut self, id: BlockId, text: &str) {
        if self.memory.get(&id).is_some_and(|body| body.0 == text) {
            return;
        }
        self.issued += 1;
        self.memory.insert(id, (text.into(), self.issued));
    }

    fn commit(&mut self, request: RequestId, fingerprint: &Fingerprint, block: BlockId) -> Durable {
        if self.memory != self.durable {
            self.durable = self.memory.clone();
            self.version += 1;
        }
        let durable = Durable {
            version: self.version,
            body: token(&self.durable[&block]),
        };
        self.receipts
            .insert(request, (fingerprint.clone(), durable.clone()));
        *self.committed.entry(request).or_default() += 1;
        durable
    }

    /// Reopening keeps only durable state, as the real adapter does. A change lost this way
    /// may be applied again by resending its request; that is not a double application.
    fn reopen(&mut self) {
        self.memory = self.durable.clone();
        self.pending = None;
        self.broken = false;
        self.applied.clear();
    }
}

#[derive(Debug)]
struct Refused(&'static str);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Refused {}

fn failure(reason: &'static str) -> StoreFailure {
    StoreFailure::new(Refused(reason))
}

#[derive(Clone)]
struct FakeStore(Rc<RefCell<Model>>);

impl DocumentStore for FakeStore {
    fn durable_version(&self) -> u64 {
        self.0.borrow().version
    }

    fn receipt(
        &self,
        request: RequestId,
        fingerprint: &Fingerprint,
    ) -> Result<Option<Receipt>, StoreFailure> {
        Ok(self
            .0
            .borrow()
            .receipts
            .get(&request)
            .map(|(stored, durable)| Receipt {
                matches: stored == fingerprint,
                durable: durable.clone(),
            }))
    }

    fn presence(&self, id: BlockId) -> Result<Option<BlockPresence>, StoreFailure> {
        Ok(self
            .0
            .borrow()
            .memory
            .get(&id)
            .map(|body| BlockPresence::Body(token(body))))
    }

    fn apply(
        &mut self,
        request: RequestId,
        fingerprint: &Fingerprint,
        change: &DocumentChange,
    ) -> Result<Durable, ApplyFailure> {
        let mut model = self.0.borrow_mut();
        assert!(
            model.pending.is_none() && !model.broken,
            "apply while not clean"
        );
        match model.take_fault() {
            Fault::Partial => {
                model.broken = true;
                Err(ApplyFailure::Partial(failure("partial")))
            }
            fault => {
                let block = match change {
                    DocumentChange::CreateDocument { id } => {
                        model.set_body(*id, "");
                        *id
                    }
                    DocumentChange::SetBody { id, body } => {
                        model.set_body(*id, body);
                        *id
                    }
                };
                *model.applied.entry(request).or_default() += 1;
                match fault {
                    Fault::None => Ok(model.commit(request, fingerprint, block)),
                    Fault::BeforeCommit => {
                        model.pending = Some(block);
                        Err(ApplyFailure::NotDurable(failure("before commit")))
                    }
                    Fault::AfterCommit | Fault::Partial => {
                        model.commit(request, fingerprint, block);
                        model.pending = Some(block);
                        Err(ApplyFailure::NotDurable(failure("result lost")))
                    }
                }
            }
        }
    }

    fn persist_pending(
        &mut self,
        request: RequestId,
        fingerprint: &Fingerprint,
    ) -> Result<Durable, StoreFailure> {
        let mut model = self.0.borrow_mut();
        let block = model
            .pending
            .expect("persist_pending without a pending change");
        assert!(
            !model.receipts.contains_key(&request),
            "persist_pending would append a committed request twice"
        );
        match model.take_fault() {
            Fault::None | Fault::Partial => {
                let durable = model.commit(request, fingerprint, block);
                model.pending = None;
                Ok(durable)
            }
            Fault::BeforeCommit => Err(failure("before commit")),
            Fault::AfterCommit => {
                model.commit(request, fingerprint, block);
                Err(failure("result lost"))
            }
        }
    }

    fn acknowledge_durable(&mut self, version: u64) -> Result<(), StoreFailure> {
        let mut model = self.0.borrow_mut();
        assert!(
            model.pending.is_some(),
            "acknowledge without a pending change"
        );
        assert_eq!(
            model.memory, model.durable,
            "acknowledged state is not durable"
        );
        assert_eq!(version, model.version);
        model.pending = None;
        Ok(())
    }

    fn committed_view(&self) -> Result<WorkspaceView, StoreFailure> {
        let model = self.0.borrow();
        if model.pending.is_some() || model.broken {
            return Err(failure("not clean"));
        }
        Ok(WorkspaceView {
            version: model.version,
            topics: model
                .durable
                .iter()
                .map(|(id, body)| TopicView {
                    blocks: vec![BlockView {
                        id: *id,
                        parent: None,
                        depth: 0,
                        content: BlockContent::Body(BodyView {
                            text: body.0.clone(),
                            version: token(body),
                        }),
                    }],
                })
                .collect(),
        })
    }
}

#[derive(Debug, Clone)]
enum Op {
    Create {
        block: u8,
        fault: Fault,
    },
    Edit {
        block: u8,
        body: u8,
        stale: bool,
        fault: Fault,
    },
    ResendLast,
    Retry {
        fault: Fault,
    },
    View,
    Reopen,
}

fn fault() -> impl Strategy<Value = Fault> {
    prop_oneof![
        4 => Just(Fault::None),
        2 => Just(Fault::BeforeCommit),
        2 => Just(Fault::AfterCommit),
        1 => Just(Fault::Partial),
    ]
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0u8..4, fault()).prop_map(|(block, fault)| Op::Create { block, fault }),
        (0u8..4, 0u8..3, any::<bool>(), fault()).prop_map(|(block, body, stale, fault)| {
            Op::Edit {
                block,
                body,
                stale,
                fault,
            }
        }),
        Just(Op::ResendLast),
        fault().prop_map(|fault| Op::Retry { fault }),
        Just(Op::View),
        Just(Op::Reopen),
    ]
}

/// Checks the V01 invariants after one step.
fn check(
    model: &Model,
    coordinator: &DocumentCoordinator<FakeStore>,
    outcome: &Result<Saved, CommandError>,
    request: Option<&Request>,
    last_version: &mut u64,
) {
    // The published version never exceeds the durable one, and never goes back.
    assert!(coordinator.version() <= model.version);
    assert!(model.version >= *last_version);
    *last_version = model.version;
    // No request is applied twice to an open document, nor made durable twice.
    assert!(model.applied.values().all(|count| *count <= 1));
    assert!(model.committed.values().all(|count| *count <= 1));
    if let Ok(saved) = outcome {
        assert!(!coordinator.is_dirty());
        assert!(saved.version <= model.version);
        if let Some(request) = request {
            // Fresh or replayed, the answer is the result recorded for this very request.
            assert_eq!(saved.request, request.id);
            assert_eq!(saved.block, request.command.target());
            let (_, recorded) = &model.receipts[&request.id];
            assert_eq!(
                (saved.version, &saved.body),
                (recorded.version, &recorded.body)
            );
        }
        if let (Some(request), false) = (request, saved.replayed) {
            match &request.command {
                DocumentCommand::CreateDocument { id } => assert!(model.durable.contains_key(id)),
                DocumentCommand::UpdateBody { id, body, .. } => {
                    assert_eq!(&model.durable[id].0, body);
                    assert_eq!(saved.body, token(&model.durable[id]));
                }
            }
        }
    }
    // Reads publish durable state only, and only when nothing is pending.
    match coordinator.view() {
        Ok(view) => {
            assert!(!coordinator.is_dirty());
            assert_eq!(view.version, model.version);
            let published: BTreeMap<_, _> = view
                .blocks()
                .filter_map(|b| Some((b.id, b.own_body()?.clone())))
                .collect();
            let durable: BTreeMap<_, _> = model
                .durable
                .iter()
                .map(|(id, body)| {
                    let (text, version) = (body.0.clone(), token(body));
                    (*id, BodyView { text, version })
                })
                .collect();
            assert_eq!(published, durable);
        }
        Err(error) => assert!(matches!(
            error,
            CommandError::PersistPending | CommandError::RecoveryRequired
        )),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn the_coordinator_publishes_only_durable_changes_and_never_applies_twice(
        ops in prop::collection::vec(op(), 1..40)
    ) {
        let model = Rc::new(RefCell::new(Model::default()));
        let mut coordinator = DocumentCoordinator::new(FakeStore(model.clone()));
        let mut last: Option<Request> = None;
        let mut last_version = 0;
        let mut issued: u128 = 0;
        let mut fresh_request = || { issued += 1; RequestId::new(Uuid::from_u128(issued)) };
        for op in ops {
            let (outcome, request) = match op {
                Op::Create { block: n, fault } => {
                    let request = Request {
                        id: fresh_request(),
                        command: DocumentCommand::CreateDocument { id: block(n) },
                    };
                    model.borrow_mut().fault = Some(fault);
                    (coordinator.execute(request.clone()), Some(request))
                }
                Op::Edit { block: n, body, stale, fault } => {
                    // The version of this Block only; other Blocks may have changed since.
                    let saved = model.borrow().durable.get(&block(n)).map(token);
                    let known = saved.is_some();
                    let request = Request {
                        id: fresh_request(),
                        command: DocumentCommand::UpdateBody {
                            id: block(n),
                            base: saved.filter(|_| !stale).unwrap_or_else(|| version("old")),
                            body: ["", "a", "本文"][usize::from(body)].into(),
                        },
                    };
                    let ready = coordinator.is_ready();
                    let before = model.borrow().memory.clone();
                    model.borrow_mut().fault = Some(fault);
                    let outcome = coordinator.execute(request.clone());
                    let conflict = matches!(
                        outcome,
                        Err(CommandError::Plan(PlanError::BodyConflict(_)))
                    );
                    prop_assert_eq!(conflict, ready && known && stale);
                    if conflict {
                        prop_assert_eq!(&before, &model.borrow().memory);
                    }
                    (outcome, Some(request))
                }
                Op::ResendLast => match last.clone() {
                    Some(request) => (coordinator.execute(request.clone()), Some(request)),
                    None => continue,
                },
                Op::Retry { fault } => {
                    model.borrow_mut().fault = Some(fault);
                    (coordinator.retry(), None)
                }
                // `check` reads the view after every step.
                Op::View => (Err(CommandError::NothingToRetry), None),
                Op::Reopen => {
                    model.borrow_mut().reopen();
                    coordinator = DocumentCoordinator::new(FakeStore(model.clone()));
                    (Err(CommandError::NothingToRetry), None)
                }
            };
            model.borrow_mut().fault = None;
            check(&model.borrow(), &coordinator, &outcome, request.as_ref(), &mut last_version);
            if let Some(request) = request {
                last = Some(request);
            }
        }
    }
}
