//! V01 integration tests (I): the product application entry (`DocumentCoordinator`) over the
//! real Loro/SQLite document adapter. Persistence failures are injected from a second
//! connection with a SQLite trigger, so the product code carries no test hook.

use radiora_core::app::{
    BodyVersion, CommandError, DocumentCommand, DocumentCoordinator, PlanError, Request, RequestId,
};
use radiora_core::model::BlockId;
use radiora_infra::workspace::{WorkspaceError, WorkspaceStore, issue_block_id};
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use tempfile::TempDir;
use uuid::Uuid;

type Coordinator = DocumentCoordinator<WorkspaceStore>;

fn temp_db() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("temporary directory");
    let path = dir.path().join("workspace.db");
    (dir, path)
}

fn open(path: &Path) -> Coordinator {
    DocumentCoordinator::new(WorkspaceStore::open(path).expect("open the workspace"))
}

fn block() -> BlockId {
    issue_block_id().expect("UUIDv7 block id")
}

fn new_id() -> RequestId {
    RequestId::new(Uuid::now_v7())
}

fn create(id: RequestId, block: BlockId) -> Request {
    Request {
        id,
        command: DocumentCommand::CreateDocument { id: block },
    }
}

fn edit(id: RequestId, base: &BodyVersion, block: BlockId, body: &str) -> Request {
    Request {
        id,
        command: DocumentCommand::UpdateBody {
            id: block,
            base: base.clone(),
            body: body.into(),
        },
    }
}

/// Creates a document and returns the version of its empty body.
fn created(app: &mut Coordinator, block: BlockId) -> BodyVersion {
    app.execute(create(new_id(), block)).expect("create").body
}

/// Saves `body` on top of `base` with a new request and returns the new body version.
fn save(app: &mut Coordinator, base: &BodyVersion, block: BlockId, body: &str) -> BodyVersion {
    app.execute(edit(new_id(), base, block, body))
        .expect("edit")
        .body
}

fn is_conflict(error: &CommandError, block: BlockId) -> bool {
    matches!(error, CommandError::Plan(PlanError::BodyConflict(id)) if *id == block)
}

fn bodies(coordinator: &Coordinator) -> Vec<(BlockId, String)> {
    coordinator
        .view()
        .expect("committed view")
        .blocks()
        .map(|block| {
            let body = block.own_body().expect("a body");
            (block.id, body.text.clone())
        })
        .collect()
}

fn set_write_failure(path: &Path, enabled: bool) {
    let db = Connection::open(path).expect("second connection");
    db.execute_batch(if enabled {
        "CREATE TRIGGER reject_update BEFORE INSERT ON updates
         BEGIN SELECT RAISE(ABORT, 'injected write failure'); END;"
    } else {
        "DROP TRIGGER reject_update;"
    })
    .expect("toggle the injected failure");
}

#[test]
fn a_new_workspace_is_empty_at_version_zero() {
    let (_dir, path) = temp_db();
    let view = open(&path).view().expect("view");
    assert_eq!(view.version, 0);
    assert!(view.topics.is_empty());
}

#[test]
fn saved_documents_and_bodies_survive_reopening() {
    let (_dir, path) = temp_db();
    let (first, second) = (block(), block());
    {
        let mut app = open(&path);
        let first_base = created(&mut app, first);
        let second_base = created(&mut app, second);
        save(&mut app, &first_base, first, "思索の連鎖 🌱\n二行目");
        let second_base = save(&mut app, &second_base, second, "後で消す");
        save(&mut app, &second_base, second, "");
        assert_eq!(app.version(), 5);
    }
    let app = open(&path);
    assert_eq!(app.version(), 5);
    assert_eq!(
        bodies(&app),
        vec![
            (first, "思索の連鎖 🌱\n二行目".into()),
            (second, String::new())
        ]
    );
    let view = app.view().expect("view");
    assert!(
        view.topics
            .iter()
            .all(|topic| topic.blocks.len() == 1 && topic.blocks[0].parent.is_none())
    );
}

#[test]
fn the_saved_body_version_is_the_one_the_read_model_publishes() {
    let (_dir, path) = temp_db();
    let id = block();
    let mut app = open(&path);
    let base = created(&mut app, id);
    let published = |app: &Coordinator| {
        app.view().expect("view").topics[0].blocks[0]
            .own_body()
            .expect("a body")
            .version
            .clone()
    };
    assert_eq!(published(&app), base);
    let saved = save(&mut app, &base, id, "本文");
    assert_ne!(saved, base);
    assert_eq!(published(&app), saved);
    drop(app);
    assert_eq!(published(&open(&path)), saved);
}

#[test]
fn a_resent_request_returns_its_recorded_result_without_reapplying() {
    let (_dir, path) = temp_db();
    let id = block();
    let mut app = open(&path);
    let base = created(&mut app, id);
    let request = edit(new_id(), &base, id, "once");
    let first = app.execute(request.clone()).expect("edit");
    assert_eq!((first.version, first.replayed), (2, false));
    // The base is no longer current, but the request is recognised before the version check.
    let resent = app.execute(request.clone()).expect("resend");
    assert_eq!((resent.version, resent.replayed), (2, true));
    assert_eq!(resent.body, first.body);
    drop(app);
    let mut reopened = open(&path);
    assert_eq!(reopened.execute(request).expect("resend"), resent);
    assert_eq!(reopened.version(), 2);
    assert_eq!(bodies(&reopened), vec![(id, "once".into())]);
}

/// A replay must not hand out the current version: the client would overwrite the edit made
/// in between without noticing it.
#[test]
fn a_replay_returns_the_body_version_of_its_own_save() {
    let (_dir, path) = temp_db();
    let id = block();
    let mut app = open(&path);
    let base = created(&mut app, id);
    let request = edit(new_id(), &base, id, "mine");
    let mine = app.execute(request.clone()).expect("edit");
    save(&mut app, &mine.body, id, "theirs");

    let replay = app.execute(request).expect("resend");
    assert_eq!(replay.body, mine.body);
    let error = app
        .execute(edit(new_id(), &replay.body, id, "mine, continued"))
        .unwrap_err();
    assert!(is_conflict(&error, id));
    assert_eq!(bodies(&app), vec![(id, "theirs".into())]);
}

#[test]
fn a_request_id_cannot_be_reused_for_another_operation() {
    let (_dir, path) = temp_db();
    let id = block();
    let mut app = open(&path);
    let base = created(&mut app, id);
    let request = new_id();
    app.execute(edit(request, &base, id, "first"))
        .expect("edit");
    let error = app.execute(edit(request, &base, id, "second")).unwrap_err();
    assert!(matches!(error, CommandError::RequestReused(reused) if reused == request));
    assert_eq!(bodies(&app), vec![(id, "first".into())]);
}

#[test]
fn an_unchanged_body_is_recorded_without_a_new_version() {
    let (_dir, path) = temp_db();
    let id = block();
    let mut app = open(&path);
    let base = created(&mut app, id);
    let base = save(&mut app, &base, id, "same");
    let no_op = app
        .execute(edit(new_id(), &base, id, "same"))
        .expect("no-op edit");
    assert_eq!((no_op.version, no_op.replayed), (2, false));
    assert_eq!(no_op.body, base);
}

#[test]
fn an_older_body_version_conflicts_even_when_the_text_returned_to_it() {
    let (_dir, path) = temp_db();
    let id = block();
    let mut app = open(&path);
    let empty = created(&mut app, id);
    let written = save(&mut app, &empty, id, "text");
    save(&mut app, &written, id, "");
    let before = app.view().expect("view");
    for old in [&empty, &written] {
        let error = app.execute(edit(new_id(), old, id, "older")).unwrap_err();
        assert!(is_conflict(&error, id));
    }
    assert_eq!(app.view().expect("view"), before, "nothing changed");
}

#[test]
fn saving_another_block_is_not_a_conflict() {
    let (_dir, path) = temp_db();
    let (first, second) = (block(), block());
    let mut app = open(&path);
    let first_base = created(&mut app, first);
    let second_base = created(&mut app, second);
    save(&mut app, &second_base, second, "other");
    save(&mut app, &first_base, first, "mine");
    assert_eq!(
        bodies(&app),
        vec![(first, "mine".into()), (second, "other".into())]
    );
}

#[test]
fn unknown_and_duplicate_blocks_are_rejected() {
    let (_dir, path) = temp_db();
    let id = block();
    let missing = block();
    let mut app = open(&path);
    let base = created(&mut app, id);
    let error = app
        .execute(edit(new_id(), &base, missing, "x"))
        .unwrap_err();
    assert!(
        matches!(error, CommandError::Plan(PlanError::UnknownBlock(unknown)) if unknown == missing)
    );
    let error = app.execute(create(new_id(), id)).unwrap_err();
    assert!(
        matches!(error, CommandError::Plan(PlanError::DuplicateBlock(duplicate)) if duplicate == id)
    );
    assert_eq!(app.version(), 1);
}

#[test]
fn a_failed_save_stays_dirty_and_retry_persists_it_once() {
    let (_dir, path) = temp_db();
    let (id, other) = (block(), block());
    let mut app = open(&path);
    let base = created(&mut app, id);
    let other_base = created(&mut app, other);

    set_write_failure(&path, true);
    let request = edit(new_id(), &base, id, "saved late");
    let error = app.execute(request.clone()).unwrap_err();
    assert!(matches!(error, CommandError::Persist(_)));
    assert!(app.is_dirty());
    assert_eq!(app.version(), 2);
    assert!(matches!(app.view(), Err(CommandError::PersistPending)));
    let refused = app
        .execute(edit(new_id(), &other_base, other, "other"))
        .unwrap_err();
    assert!(matches!(refused, CommandError::PersistPending));
    assert!(matches!(app.retry(), Err(CommandError::Persist(_))));

    set_write_failure(&path, false);
    let retried = app.retry().expect("retry");
    assert_eq!((retried.version, retried.replayed), (3, false));
    assert_eq!((retried.request, retried.block), (request.id, id));
    assert!(!app.is_dirty());
    assert!(matches!(app.retry(), Err(CommandError::NothingToRetry)));
    let again = app.execute(request).expect("resend");
    assert_eq!((again.version, again.replayed), (3, true));
    assert_eq!(again.body, retried.body);
    save(&mut app, &retried.body, id, "and then more");
    drop(app);

    let reopened = open(&path);
    assert_eq!(reopened.version(), 4);
    assert_eq!(
        bodies(&reopened),
        vec![(id, "and then more".into()), (other, String::new())]
    );
}

#[test]
fn resending_the_failed_request_persists_it_like_retry() {
    let (_dir, path) = temp_db();
    let id = block();
    let mut app = open(&path);
    let base = created(&mut app, id);

    set_write_failure(&path, true);
    let request = new_id();
    app.execute(edit(request, &base, id, "draft")).unwrap_err();
    let reused = app
        .execute(edit(request, &base, id, "changed"))
        .unwrap_err();
    assert!(matches!(reused, CommandError::RequestReused(_)));
    set_write_failure(&path, false);

    let saved = app
        .execute(edit(request, &base, id, "draft"))
        .expect("resend");
    assert_eq!((saved.version, saved.replayed), (2, false));
    assert_eq!(bodies(&app), vec![(id, "draft".into())]);
}

#[test]
fn an_unsaved_change_is_lost_on_reopen_and_its_request_applies_once() {
    let (_dir, path) = temp_db();
    let id = block();
    let mut app = open(&path);
    let base = created(&mut app, id);
    let base = save(&mut app, &base, id, "durable");
    set_write_failure(&path, true);
    let request = edit(new_id(), &base, id, "durable, then more");
    app.execute(request.clone()).unwrap_err();
    drop(app);
    set_write_failure(&path, false);

    let mut reopened = open(&path);
    assert_eq!(reopened.version(), 2);
    assert_eq!(bodies(&reopened), vec![(id, "durable".into())]);
    let saved = reopened.execute(request.clone()).expect("resend");
    assert_eq!((saved.version, saved.replayed), (3, false));
    assert!(reopened.execute(request).expect("resend again").replayed);
    assert_eq!(bodies(&reopened), vec![(id, "durable, then more".into())]);
}

#[test]
fn another_store_schema_version_is_refused() {
    let (_dir, path) = temp_db();
    drop(WorkspaceStore::open(&path).expect("create"));
    Connection::open(&path)
        .expect("second connection")
        .execute(
            "UPDATE store_meta SET value = '99' WHERE key = 'schema_version'",
            [],
        )
        .expect("change the schema marker");
    let error = WorkspaceStore::open(&path).err().expect("refused");
    assert!(matches!(
        error,
        WorkspaceError::SchemaMismatch { expected: 2, .. }
    ));
}

#[test]
fn a_database_of_another_application_is_refused() {
    let (_dir, path) = temp_db();
    Connection::open(&path)
        .expect("foreign database")
        .execute_batch("CREATE TABLE notes (id INTEGER PRIMARY KEY, text TEXT);")
        .expect("foreign table");
    let error = WorkspaceStore::open(&path).err().expect("refused");
    assert!(matches!(error, WorkspaceError::NotWorkspace(_)));
}

#[test]
fn the_database_is_left_in_wal_mode() {
    let (_dir, path) = temp_db();
    let _store = WorkspaceStore::open(&path).expect("open");
    let journal: String = Connection::open(&path)
        .expect("second connection")
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .expect("journal mode");
    assert_eq!(journal, "wal");
}

/// Pins the stored layout to schema v1 of `docs/design/v3-legacy-import-mapping.md` §2/§3,
/// which the Legacy Importer writes too. Reads SQLite and Loro directly.
#[test]
fn the_stored_document_follows_the_shared_schema_v1() {
    use loro::{Container, LoroDoc, LoroValue, TreeParentId, ValueOrContainer};

    let (_dir, path) = temp_db();
    let id = block();
    {
        let mut app = open(&path);
        let base = created(&mut app, id);
        save(&mut app, &base, id, "本文");
    }
    let db = Connection::open(&path).expect("second connection");
    let snapshot: Vec<u8> = db
        .query_row("SELECT bytes FROM snapshot WHERE id = 1", [], |row| {
            row.get(0)
        })
        .expect("snapshot row");
    let doc = LoroDoc::from_snapshot(&snapshot).expect("snapshot");
    let mut query = db
        .prepare("SELECT bytes FROM updates ORDER BY seq")
        .expect("updates");
    for update in query
        .query_map([], |row| row.get::<_, Vec<u8>>(0))
        .expect("update rows")
    {
        doc.import(&update.expect("update")).expect("import");
    }

    let meta = doc.get_map("meta");
    assert_eq!(
        meta.get("schemaVersion")
            .map(|value| value.get_deep_value()),
        Some(LoroValue::I64(1))
    );
    let Some(LoroValue::String(workspace_id)) =
        meta.get("workspaceId").map(|value| value.get_deep_value())
    else {
        panic!("workspaceId is missing");
    };
    assert_eq!(
        workspace_id
            .parse::<Uuid>()
            .expect("UUID")
            .get_version_num(),
        7
    );

    let tree = doc.get_tree("blocks");
    let roots = tree.children(TreeParentId::Root).expect("roots");
    assert_eq!(roots.len(), 1);
    let node = tree.get_meta(roots[0]).expect("node metadata");
    assert_eq!(
        node.get("id").map(|value| value.get_deep_value()),
        Some(LoroValue::String(id.to_string().into()))
    );
    assert_eq!(
        node.get("kind").map(|value| value.get_deep_value()),
        Some(LoroValue::String("block".into()))
    );
    let Some(ValueOrContainer::Container(Container::Text(text))) = node.get("text") else {
        panic!("the body is not a LoroText in the node metadata");
    };
    assert_eq!(text.to_string(), "本文");
}
