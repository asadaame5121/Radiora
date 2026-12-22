//! Enter split and line-start Backspace join (#381 採用契約, #404): placement,
//! attachments that stay with the original ID, join refusal, and the split→join round trip.
use proptest::prelude::*;
use radiora_core::model::*;
use std::collections::BTreeMap;
use uuid::{Builder, Variant, Version};

fn uuid7(seed: u32, tag: u8) -> uuid::Uuid {
    let mut bytes = [tag; 16];
    bytes[..4].copy_from_slice(&seed.to_be_bytes());
    Builder::from_random_bytes(bytes)
        .with_version(Version::SortRand)
        .with_variant(Variant::RFC4122)
        .into_uuid()
}
fn id(seed: u32) -> BlockId {
    BlockId::from_uuid(uuid7(seed, 0xB0)).unwrap()
}
fn entry(seed: u32) -> TrashEntryId {
    TrashEntryId::from_uuid(uuid7(seed, 0xE0)).unwrap()
}
fn ids(seeds: &[u32]) -> Vec<BlockId> {
    seeds.iter().map(|seed| id(*seed)).collect()
}
fn owned(markdown: &str) -> BlockContent {
    BlockContent::Owned(OwnedContent {
        markdown: markdown.to_owned(),
        aliases: Vec::new(),
    })
}
fn link_to(seed: u32) -> String {
    format!("[x]({})", block_link_url(id(seed)))
}
fn expanded(_: BlockId) -> bool {
    true
}
fn collapsed(_: BlockId) -> bool {
    false
}

/// Appends a new Block as the last child of `parent` (fixture helper).
fn add_child(outline: &mut Outline, parent: u32, child: u32) {
    let len = outline.children(id(parent)).len();
    let root = match outline.membership(id(parent)) {
        Some(Membership::Topic { root }) => root,
        other => panic!("{other:?}"),
    };
    outline.create_first_child(root, id(child)).unwrap();
    outline.move_block(id(child), id(parent), len).unwrap();
}

/// Document 1 with children 2 and 3 (3 has child 4).
fn sample() -> Outline {
    let mut outline = Outline::new();
    outline.create_document(id(1)).unwrap();
    outline.create_first_child(id(1), id(2)).unwrap();
    outline.insert_after(id(2), id(3)).unwrap();
    add_child(&mut outline, 3, 4);
    outline.validate().unwrap();
    outline
}

fn contents(bodies: &[(u32, &str)]) -> BTreeMap<BlockId, BlockContent> {
    bodies
        .iter()
        .map(|(seed, body)| (id(*seed), owned(body)))
        .collect()
}

// ---- split planning and placement --------------------------------------------------------

#[test]
fn middle_split_keeps_head_on_the_original() {
    let outline = sample();
    let plan = plan_split(&outline, id(2), &owned("hello world"), 5).unwrap();
    assert_eq!(
        plan,
        SplitPlan::Split {
            head: "hello".to_owned(),
            tail: " world".to_owned()
        }
    );
    assert_eq!(
        plan_split(&outline, id(2), &owned("hello"), 0),
        Ok(SplitPlan::EmptyBefore)
    );
    assert_eq!(
        plan_split(&outline, id(2), &owned("hello"), 5),
        Ok(SplitPlan::EmptyBelow)
    );
}

#[test]
fn roots_and_reference_items_are_never_split() {
    let outline = sample();
    assert_eq!(
        plan_split(&outline, id(1), &owned("Title"), 2),
        Ok(SplitPlan::EmptyBelow)
    );
    assert_eq!(
        plan_split(&outline, id(1), &owned("Title"), 0),
        Ok(SplitPlan::EmptyBelow)
    );
    let reference = BlockContent::Reference(ReferenceItem::from_persisted(id(1), None));
    assert_eq!(
        plan_split(&outline, id(2), &reference, 0),
        Ok(SplitPlan::EmptyBelow)
    );
    let mut root_enter = outline.clone();
    SplitPlan::EmptyBelow
        .apply(&mut root_enter, id(1), id(5), false)
        .unwrap();
    assert_eq!(root_enter.children(id(1)), ids(&[5, 2, 3]));
}

#[test]
fn split_of_trashed_or_unknown_blocks_is_rejected() {
    let mut outline = sample();
    outline.trash(id(3), entry(1)).unwrap();
    assert_eq!(
        plan_split(&outline, id(4), &owned("ab"), 1),
        Err(SplitError::Structure(StructureError::InTrash { id: id(4) }))
    );
    assert_eq!(
        plan_split(&outline, id(77), &owned("ab"), 1),
        Err(SplitError::Structure(StructureError::UnknownBlock {
            id: id(77)
        }))
    );
}

#[test]
fn new_block_goes_right_below_in_display_order() {
    let split = SplitPlan::Split {
        head: "a".to_owned(),
        tail: "b".to_owned(),
    };
    // Expanded parent with children: the new Block is its first child.
    let mut outline = sample();
    split.apply(&mut outline, id(3), id(5), true).unwrap();
    assert_eq!(outline.children(id(3)), ids(&[5, 4]));
    // Collapsed: the next sibling; the children stay under the original.
    let mut outline = sample();
    split.apply(&mut outline, id(3), id(5), false).unwrap();
    assert_eq!(outline.children(id(1)), ids(&[2, 3, 5]));
    assert_eq!(outline.children(id(3)), ids(&[4]));
    // A leaf ignores the fold state.
    let mut outline = sample();
    split.apply(&mut outline, id(2), id(5), true).unwrap();
    assert_eq!(outline.children(id(1)), ids(&[2, 5, 3]));
    // Start of the body: an empty previous sibling.
    let mut outline = sample();
    SplitPlan::EmptyBefore
        .apply(&mut outline, id(3), id(5), true)
        .unwrap();
    assert_eq!(outline.children(id(1)), ids(&[2, 5, 3]));
    assert_eq!(outline.children(id(3)), ids(&[4]));
    outline.validate().unwrap();
    // IDs are never reused.
    assert_eq!(
        split.apply(&mut outline, id(3), id(2), true),
        Err(StructureError::AlreadyIssued { id: id(2) })
    );
}

#[test]
fn attachments_stay_with_the_original_id() {
    let mut outline = sample();
    let original = Block {
        id: id(2),
        content: BlockContent::Owned(OwnedContent {
            markdown: "head tail".to_owned(),
            aliases: vec![PlainLabel::new("alias").unwrap()],
        }),
        presence: Presence::Live,
    };
    let referrer = Block {
        id: id(3),
        content: owned(&link_to(2)),
        presence: Presence::Live,
    };
    let SplitPlan::Split { head, tail } =
        plan_split(&outline, id(2), &original.content, 4).unwrap()
    else {
        panic!("middle split expected");
    };
    SplitPlan::Split {
        head: head.clone(),
        tail: tail.clone(),
    }
    .apply(&mut outline, id(2), id(5), false)
    .unwrap();
    let head_block = Block {
        content: BlockContent::Owned(OwnedContent {
            markdown: head,
            aliases: vec![PlainLabel::new("alias").unwrap()],
        }),
        ..original
    };
    let tail_block = Block {
        id: id(5),
        content: owned(&tail),
        presence: Presence::Live,
    };
    let blocks = [head_block, tail_block, referrer];
    let before = JoinBlockers::count(id(2), &blocks, &[], 0);
    assert_eq!(before.inbound_links, 1);
    assert_eq!(before.aliases, 1);
    assert_eq!(JoinBlockers::count(id(5), &blocks, &[], 0).total(), 0);
}

// ---- join --------------------------------------------------------------------------------

#[test]
fn previous_in_view_follows_fold_state() {
    let outline = sample();
    assert_eq!(outline.previous_in_view(id(2), expanded), Some(id(1)));
    assert_eq!(outline.previous_in_view(id(3), expanded), Some(id(2)));
    assert_eq!(outline.previous_in_view(id(4), expanded), Some(id(3)));
    assert_eq!(outline.previous_in_view(id(1), expanded), None);
    let mut nested = sample();
    nested.insert_after(id(3), id(5)).unwrap();
    assert_eq!(nested.previous_in_view(id(5), expanded), Some(id(4)));
    assert_eq!(nested.previous_in_view(id(5), collapsed), Some(id(3)));
}

#[test]
fn join_appends_body_and_children_to_the_previous_block() {
    let mut outline = sample();
    let bodies = contents(&[(2, "ab"), (3, "cd"), (4, "x")]);
    let plan = plan_join(
        &outline,
        id(3),
        expanded,
        |b| bodies.get(&b),
        &JoinBlockers::default(),
    )
    .unwrap();
    assert_eq!(
        plan,
        JoinPlan {
            into: id(2),
            body: "abcd".to_owned(),
            seam: 2
        }
    );
    plan.apply(&mut outline, id(3)).unwrap();
    assert_eq!(outline.children(id(1)), ids(&[2]));
    assert_eq!(outline.children(id(2)), ids(&[4]));
    assert!(!outline.contains(id(3)));
    assert!(outline.is_retired(id(3)));
    outline.validate().unwrap();
    // The retired ID cannot be issued again.
    assert_eq!(
        outline.insert_after(id(2), id(3)),
        Err(StructureError::AlreadyIssued { id: id(3) })
    );
}

#[test]
fn join_into_last_visible_descendant_appends_children_last() {
    // 1 → [2 → [5, 6], 3 → [4]]
    let mut outline = sample();
    add_child(&mut outline, 2, 5);
    add_child(&mut outline, 2, 6);
    let bodies = contents(&[(2, ""), (3, "B"), (4, ""), (5, ""), (6, "P")]);
    let plan = plan_join(
        &outline,
        id(3),
        expanded,
        |b| bodies.get(&b),
        &JoinBlockers::default(),
    )
    .unwrap();
    assert_eq!(plan.into, id(6));
    assert_eq!(plan.body, "PB");
    plan.apply(&mut outline, id(3)).unwrap();
    assert_eq!(outline.children(id(6)), ids(&[4]));
    // Collapsed 2: the join goes into 2 itself, after its existing children.
    let mut outline = sample();
    add_child(&mut outline, 2, 5);
    let plan = plan_join(
        &outline,
        id(3),
        collapsed,
        |b| bodies.get(&b),
        &JoinBlockers::default(),
    )
    .unwrap();
    assert_eq!(plan.into, id(2));
    plan.apply(&mut outline, id(3)).unwrap();
    assert_eq!(outline.children(id(2)), ids(&[5, 4]));
    outline.validate().unwrap();
}

#[test]
fn join_into_parent_keeps_display_order() {
    // 1 → [2 → [5 → [7, 8], 6]]; joining 5 into 2 puts 7, 8 where 5 was, before 6.
    let mut outline = sample();
    add_child(&mut outline, 2, 5);
    add_child(&mut outline, 2, 6);
    add_child(&mut outline, 5, 7);
    add_child(&mut outline, 5, 8);
    let bodies = contents(&[(2, "P"), (5, "B")]);
    let plan = plan_join(
        &outline,
        id(5),
        expanded,
        |b| bodies.get(&b),
        &JoinBlockers::default(),
    )
    .unwrap();
    assert_eq!(plan.into, id(2));
    plan.apply(&mut outline, id(5)).unwrap();
    assert_eq!(outline.children(id(2)), ids(&[7, 8, 6]));
    outline.validate().unwrap();
}

#[test]
fn join_does_nothing_at_document_boundaries_and_reference_items() {
    let outline = sample();
    let mut bodies = contents(&[(1, "T"), (2, "a"), (3, "b"), (4, "c")]);
    let none = JoinBlockers::default();
    assert_eq!(
        plan_join(&outline, id(1), expanded, |b| bodies.get(&b), &none),
        Err(JoinError::Skipped(JoinSkipped::DocumentRoot))
    );
    assert_eq!(
        plan_join(&outline, id(2), expanded, |b| bodies.get(&b), &none),
        Err(JoinError::Skipped(JoinSkipped::IntoDocumentRoot))
    );
    bodies.insert(
        id(2),
        BlockContent::Reference(ReferenceItem::from_persisted(id(4), None)),
    );
    assert_eq!(
        plan_join(&outline, id(3), expanded, |b| bodies.get(&b), &none),
        Err(JoinError::Skipped(JoinSkipped::ReferenceItem))
    );
    bodies.insert(id(2), owned("a"));
    bodies.insert(
        id(3),
        BlockContent::Reference(ReferenceItem::from_persisted(id(4), None)),
    );
    assert_eq!(
        plan_join(&outline, id(3), expanded, |b| bodies.get(&b), &none),
        Err(JoinError::Skipped(JoinSkipped::ReferenceItem))
    );
}

#[test]
fn every_kind_of_attachment_rejects_the_join() {
    let target = id(3);
    let live = |seed: u32, content: BlockContent| Block {
        id: id(seed),
        content,
        presence: Presence::Live,
    };
    let trashed_link = Block {
        presence: Presence::Trashed(entry(1)),
        ..live(20, owned(&link_to(3)))
    };
    let self_with_alias = live(
        3,
        BlockContent::Owned(OwnedContent {
            markdown: String::new(),
            aliases: vec![PlainLabel::new("別名").unwrap()],
        }),
    );
    let reference = live(
        21,
        BlockContent::Reference(ReferenceItem::from_persisted(target, None)),
    );
    let relation = |source: u32, other: u32| Relation {
        id: RelationId::from_uuid(uuid7(source * 100 + other, 0xA0)).unwrap(),
        kind: RelationTypeName::normalize("PARENT_OF").unwrap(),
        source: id(source),
        target: id(other),
        status: RelationStatus::Retracted,
    };
    let cases = [
        (
            JoinBlockers::count(target, &[trashed_link], &[], 0),
            "inbound_links",
        ),
        (
            JoinBlockers::count(target, &[self_with_alias], &[], 0),
            "aliases",
        ),
        (
            JoinBlockers::count(target, &[reference], &[], 0),
            "reference_items",
        ),
        (
            JoinBlockers::count(target, &[], &[relation(3, 9)], 0),
            "relations",
        ),
        (
            JoinBlockers::count(target, &[], &[relation(9, 3)], 0),
            "relations",
        ),
        (JoinBlockers::count(target, &[], &[], 1), "legacy"),
    ];
    let bodies = contents(&[(2, "a"), (3, "b")]);
    for (blockers, kind) in cases {
        assert_eq!(blockers.total(), 1, "{kind}");
        let outline = sample();
        assert_eq!(
            plan_join(&outline, target, expanded, |b| bodies.get(&b), &blockers),
            Err(JoinError::Referenced(blockers)),
            "{kind}"
        );
    }
    // Unrelated attachments do not count.
    let other = live(22, owned(&link_to(2)));
    assert_eq!(
        JoinBlockers::count(target, &[other], &[relation(2, 9)], 0).total(),
        0
    );
}

#[test]
fn split_then_join_restores_the_original_block() {
    let mut outline = sample();
    let body = "前半と後半";
    let caret = "前半".len();
    let SplitPlan::Split { head, tail } = plan_split(&outline, id(3), &owned(body), caret).unwrap()
    else {
        panic!("middle split expected");
    };
    SplitPlan::Split {
        head: head.clone(),
        tail: tail.clone(),
    }
    .apply(&mut outline, id(3), id(5), true)
    .unwrap();
    let bodies: BTreeMap<_, _> = [(id(3), owned(&head)), (id(5), owned(&tail))].into();
    let join = plan_join(
        &outline,
        id(5),
        expanded,
        |b| bodies.get(&b),
        &JoinBlockers::default(),
    )
    .unwrap();
    assert_eq!(join.into, id(3));
    assert_eq!(join.body, body);
    assert_eq!(join.seam, caret);
    join.apply(&mut outline, id(5)).unwrap();
    assert_eq!(outline.children(id(3)), ids(&[4]));
    assert_eq!(outline.children(id(1)), ids(&[2, 3]));
}

// ---- properties --------------------------------------------------------------------------

fn body_piece() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z ]{0,4}",
        Just("日本".to_owned()),
        Just("e\u{301}".to_owned()),
        Just("👨\u{200D}👩".to_owned()),
        Just("🇯🇵".to_owned()),
        Just("\r\n".to_owned()),
        Just(link_to(9)),
        Just(format!("`{}`", link_to(8))),
    ]
}

fn body() -> impl Strategy<Value = String> {
    prop::collection::vec(body_piece(), 0..6).prop_map(|pieces| pieces.concat())
}

fn char_boundaries(text: &str) -> Vec<usize> {
    text.char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn split_then_join_is_identity(
        text in body(),
        pick in any::<prop::sample::Index>(),
        open in any::<bool>(),
    ) {
        let boundaries = char_boundaries(&text);
        let caret = boundaries[pick.index(boundaries.len())];
        let before = sample();
        let mut outline = before.clone();
        let plan = plan_split(&outline, id(3), &owned(&text), caret).unwrap();
        plan.apply(&mut outline, id(3), id(5), open).unwrap();
        outline.validate().unwrap();
        let (head, tail) = match &plan {
            SplitPlan::Split { head, tail } => (head.clone(), tail.clone()),
            SplitPlan::EmptyBelow => (text.clone(), String::new()),
            SplitPlan::EmptyBefore => {
                // The empty Block is before the original; nothing to join back from below.
                prop_assert_eq!(outline.children(id(1)), ids(&[2, 5, 3]));
                return Ok(());
            }
        };
        prop_assert_eq!(format!("{head}{tail}"), text.clone());
        let bodies: BTreeMap<_, _> = [(id(3), owned(&head)), (id(5), owned(&tail))].into();
        let is_open = |_| open;
        let join = plan_join(&outline, id(5), is_open, |b| bodies.get(&b), &JoinBlockers::default())
            .unwrap();
        prop_assert_eq!(join.into, id(3));
        prop_assert_eq!(&join.body, &text);
        prop_assert_eq!(join.seam, head.len());
        join.apply(&mut outline, id(5)).unwrap();
        outline.validate().unwrap();
        for block in before.block_ids() {
            prop_assert_eq!(outline.children(block), before.children(block));
        }
        prop_assert!(outline.is_retired(id(5)));
    }
}
