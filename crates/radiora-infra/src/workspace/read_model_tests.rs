//! Read-model tests over the synthetic schema-v1 fixture (#403).

use super::fixture::{FixtureBuilder, bodies, representative};
use super::*;
use radiora_core::app::{
    BlockContent, BlockView, BodyView, CommandError, DocumentCommand, DocumentCoordinator,
    PlanError, Request, TargetView,
};

fn temp_path() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().expect("temporary directory");
    let path = dir.path().join("workspace.db");
    (dir, path)
}

fn text(block: &BlockView) -> &str {
    block
        .own_body()
        .map(|body| body.text.as_str())
        .expect("owns a body")
}

#[test]
fn the_representative_fixture_reads_as_topics_in_outline_order() {
    let (_dir, path) = temp_path();
    let ids = representative(&path).expect("fixture");
    let store = WorkspaceStore::open(&path).expect("open");
    let view = store.committed_view().expect("view");
    assert_eq!(view.version, 0);

    // The trashed Topic is left out; the other two keep document order.
    assert_eq!(view.topics.len(), 2);
    let first = &view.topics[0];
    let outline: Vec<_> = first
        .blocks
        .iter()
        .map(|block| (block.id, block.parent, block.depth))
        .collect();
    assert_eq!(
        outline,
        vec![
            (ids.first, None, 0),
            (ids.combining, Some(ids.first), 1),
            (ids.crlf, Some(ids.combining), 2),
            (ids.live_reference, Some(ids.first), 1),
            (ids.reference_child, Some(ids.live_reference), 2),
        ],
        "the trashed Block and its child are not in the outline"
    );
    assert_eq!(text(&first.blocks[0]), bodies::FIRST);
    assert_eq!(text(&first.blocks[1]), bodies::COMBINING, "not normalized");
    assert_eq!(text(&first.blocks[2]), bodies::CRLF, "CRLF kept");
    assert_eq!(text(&first.blocks[4]), bodies::REFERENCE_CHILD);

    let BlockContent::Reference {
        target,
        heading,
        resolved: TargetView::Live(shown),
    } = &first.blocks[3].content
    else {
        panic!("a live reference: {:?}", first.blocks[3]);
    };
    assert_eq!(*target, ids.combining);
    assert_eq!(heading.as_deref(), Some(bodies::HEADING));
    assert_eq!(shown.text, bodies::COMBINING);
    assert_eq!(
        Some(&shown.version),
        first.blocks[1].own_body().map(|body| &body.version),
        "a reference shows the representative's body version"
    );

    let second = &view.topics[1];
    assert_eq!(second.root().map(|root| root.id), Some(ids.second));
    let targets: Vec<_> = second.blocks[1..]
        .iter()
        .map(|block| match &block.content {
            BlockContent::Reference {
                target, resolved, ..
            } => (block.id, *target, resolved.clone()),
            other => panic!("a reference item: {other:?}"),
        })
        .collect();
    assert_eq!(
        targets,
        vec![
            (ids.trashed_reference, ids.trashed, TargetView::Trashed),
            (ids.unknown_reference, ids.unknown, TargetView::Missing),
            (ids.purged_reference, ids.purged, TargetView::Missing),
        ]
    );
}

#[test]
fn body_versions_follow_only_their_own_block_and_survive_reopening() {
    let (_dir, path) = temp_path();
    let ids = representative(&path).expect("fixture");
    let version_of = |view: &WorkspaceView, id| {
        view.blocks()
            .find(|block| block.id == id)
            .and_then(|block| block.own_body())
            .map(|body| body.version.clone())
            .expect("a body")
    };
    let mut store = WorkspaceStore::open(&path).expect("open");
    let before = store.committed_view().expect("view");
    let request = Request {
        id: RequestId::new(Uuid::now_v7()),
        command: DocumentCommand::UpdateBody {
            id: ids.combining,
            base: version_of(&before, ids.combining),
            body: "edited".into(),
        },
    };
    let change = DocumentChange::SetBody {
        id: ids.combining,
        body: "edited".into(),
    };
    store
        .apply(request.id, &request.fingerprint(), &change)
        .expect("edit");
    let after = store.committed_view().expect("view");
    assert_eq!(after.version, 1, "the publication generation grows");
    assert_ne!(
        version_of(&after, ids.combining),
        version_of(&before, ids.combining)
    );
    assert_eq!(
        version_of(&after, ids.first),
        version_of(&before, ids.first),
        "another Block's version is unchanged"
    );
    drop(store);
    let reopened = WorkspaceStore::open(&path)
        .expect("reopen")
        .committed_view()
        .expect("view");
    assert_eq!(reopened, after);
}

/// The write side refuses exactly the Blocks the read model leaves out or shows without a body
/// of their own, including a Block that is in the trash only through its ancestor.
#[test]
fn bodies_are_saved_only_for_the_blocks_the_read_model_shows_with_a_body() {
    let (_dir, path) = temp_path();
    let ids = representative(&path).expect("fixture");
    let mut app = DocumentCoordinator::new(WorkspaceStore::open(&path).expect("open"));
    let before = app.view().expect("view");
    let mut save = |id| {
        app.execute(Request {
            id: RequestId::new(Uuid::now_v7()),
            command: DocumentCommand::UpdateBody {
                id,
                base: BodyVersion::new("any"),
                body: "x".into(),
            },
        })
    };
    type Refusal = fn(BlockId) -> PlanError;
    let refusals: [(BlockId, Refusal); 9] = [
        (ids.trashed, PlanError::Trashed),
        (ids.trashed_child, PlanError::Trashed),
        (ids.trashed_topic, PlanError::Trashed),
        (ids.live_reference, PlanError::NoBody),
        (ids.trashed_reference, PlanError::NoBody),
        (ids.unknown_reference, PlanError::NoBody),
        (ids.unknown, PlanError::UnknownBlock),
        (ids.purged, PlanError::UnknownBlock),
        // Live and owning its body: only the version is wrong.
        (ids.reference_child, PlanError::BodyConflict),
    ];
    for (id, refusal) in refusals {
        let error = save(id).expect_err("refused");
        assert!(
            matches!(&error, CommandError::Plan(plan) if *plan == refusal(id)),
            "{error}"
        );
    }
    assert_eq!(app.view().expect("view"), before);
}

/// Saving a representative through the product entry changes what its reference item shows,
/// and nothing else about the item, also after reopening (#423).
#[test]
fn a_saved_body_shows_in_the_reference_item_and_keeps_its_children() {
    let (_dir, path) = temp_path();
    let ids = representative(&path).expect("fixture");
    let mut app = DocumentCoordinator::new(WorkspaceStore::open(&path).expect("open"));
    let before = app.view().expect("view");
    let base = before
        .blocks()
        .find(|block| block.id == ids.combining)
        .and_then(BlockView::own_body)
        .map(|body| body.version.clone())
        .expect("a body");
    let saved = app
        .execute(Request {
            id: RequestId::new(Uuid::now_v7()),
            command: DocumentCommand::UpdateBody {
                id: ids.combining,
                base,
                body: "直した本文\r\n🌱".into(),
            },
        })
        .expect("save");

    let mut expected = before;
    expected.version = saved.version;
    let body = BodyView {
        text: "直した本文\r\n🌱".into(),
        version: saved.body,
    };
    for block in &mut expected.topics[0].blocks {
        match &mut block.content {
            BlockContent::Body(own) if block.id == ids.combining => *own = body.clone(),
            BlockContent::Reference { resolved, .. } if block.id == ids.live_reference => {
                *resolved = TargetView::Live(body.clone());
            }
            _ => {}
        }
    }
    assert_eq!(app.view().expect("view"), expected);
    drop(app);
    let reopened = WorkspaceStore::open(&path).expect("reopen");
    assert_eq!(reopened.committed_view().expect("view"), expected);
}

#[test]
fn broken_reference_invariants_are_reported_not_guessed() {
    let cases: [fn(&mut FixtureBuilder); 2] = [
        |b| {
            let root = b.topic("root");
            let shown = b.child(root, "shown");
            let first = b.reference(root, shown, None);
            b.reference(root, first, None);
        },
        |b| {
            let root = b.topic("root");
            let target = b.child(root, "target");
            // A chain stays broken when the referenced reference item is in the trash.
            let chained = b.reference(root, target, None);
            b.trash(chained);
            b.reference(root, chained, None);
        },
    ];
    for build in cases {
        let (_dir, path) = temp_path();
        let mut builder = FixtureBuilder::new();
        build(&mut builder);
        builder.write(&path).expect("fixture");
        let store = WorkspaceStore::open(&path).expect("open");
        assert!(store.committed_view().is_err());
    }
}

#[test]
fn a_fixture_is_never_written_over_an_existing_workspace() {
    let (_dir, path) = temp_path();
    drop(WorkspaceStore::open(&path).expect("create"));
    assert!(FixtureBuilder::new().write(&path).is_err());
}
