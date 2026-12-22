//! Where Enter splits a body (#381 採用契約, #404): forward caret adjustment out of grapheme
//! clusters and internal link syntax.
use proptest::prelude::*;
use radiora_core::model::*;
use std::collections::BTreeSet;
use unicode_segmentation::UnicodeSegmentation;
use uuid::{Builder, Variant, Version};

fn id(seed: u32) -> BlockId {
    let mut bytes = [0xB0; 16];
    bytes[..4].copy_from_slice(&seed.to_be_bytes());
    let uuid = Builder::from_random_bytes(bytes)
        .with_version(Version::SortRand)
        .with_variant(Variant::RFC4122)
        .into_uuid();
    BlockId::from_uuid(uuid).unwrap()
}
fn link_to(seed: u32) -> String {
    format!("[x]({})", block_link_url(id(seed)))
}

// ---- caret adjustment -------------------------------------------------------------------

#[test]
fn caret_classifies_start_middle_and_end() {
    assert_eq!(split_point("abc", 0), Ok(SplitPoint::Start));
    assert_eq!(split_point("abc", 1), Ok(SplitPoint::Middle(1)));
    assert_eq!(split_point("abc", 3), Ok(SplitPoint::End));
    // An empty body has no "start with text": Enter creates an empty Block below.
    assert_eq!(split_point("", 0), Ok(SplitPoint::End));
    assert_eq!(split_point("日本語", 3), Ok(SplitPoint::Middle(3)));
}

#[test]
fn caret_errors_are_reported_not_guessed() {
    assert_eq!(
        split_point("abc", 4),
        Err(CaretError::OutOfRange { caret: 4, len: 3 })
    );
    assert_eq!(
        split_point("日本", 1),
        Err(CaretError::NotCharBoundary { caret: 1 })
    );
}

#[test]
fn caret_moves_to_the_end_of_a_grapheme_cluster() {
    // e + combining acute accent
    let combining = "ae\u{301}b";
    assert_eq!(split_point(combining, 2), Ok(SplitPoint::Middle(4)));
    // family emoji joined with ZWJ
    let family = "a👨\u{200D}👩\u{200D}👧b";
    let inside = "a👨\u{200D}".len();
    assert_eq!(
        split_point(family, inside),
        Ok(SplitPoint::Middle(family.len() - 1))
    );
    // regional-indicator flag
    let flag = "a🇯🇵b";
    assert_eq!(split_point(flag, 5), Ok(SplitPoint::Middle(9)));
    // CRLF is one cluster
    assert_eq!(split_point("a\r\nb", 2), Ok(SplitPoint::Middle(3)));
    // a cluster at the very end turns the split into End
    assert_eq!(split_point("ae\u{301}", 2), Ok(SplitPoint::End));
}

#[test]
fn caret_inside_internal_link_moves_after_the_link() {
    let body = format!("see {} now", link_to(9));
    let link_end = 4 + link_to(9).len();
    for caret in [5, 6, 8, link_end - 1] {
        assert_eq!(
            split_point(&body, caret),
            Ok(SplitPoint::Middle(link_end)),
            "caret {caret}"
        );
    }
    // Right before or right after the link is already outside it.
    assert_eq!(split_point(&body, 4), Ok(SplitPoint::Middle(4)));
    assert_eq!(
        split_point(&body, link_end),
        Ok(SplitPoint::Middle(link_end))
    );
    // A link that ends the body makes the split an End.
    assert_eq!(split_point(&link_to(9), 2), Ok(SplitPoint::End));
}

#[test]
fn non_links_and_external_links_do_not_move_the_caret() {
    let code = format!("`{}` tail", link_to(9));
    assert_eq!(split_point(&code, 3), Ok(SplitPoint::Middle(3)));
    let external = "[x](https://example.com) tail";
    assert_eq!(split_point(external, 2), Ok(SplitPoint::Middle(2)));
}

#[test]
fn caret_after_link_inside_a_cluster_moves_past_both() {
    // A combining mark right after `)` keeps the link end inside a cluster.
    let body = format!("{}\u{301}z", link_to(9));
    let after = link_to(9).len() + "\u{301}".len();
    assert_eq!(split_point(&body, 1), Ok(SplitPoint::Middle(after)));
}

#[test]
fn reference_definition_counts_as_link_syntax() {
    let body = format!("[x]\n\n[x]: {}\n\ntail", block_link_url(id(9)));
    let start = body.find("[x]:").unwrap();
    let after = adjusted_caret(&body, start + 2).unwrap();
    assert!(after > start + 2, "caret stays inside the definition");
    assert!(!body[start..after].contains("tail"));
}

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
    fn split_point_is_a_safe_forward_boundary(text in body(), pick in any::<prop::sample::Index>()) {
        let boundaries = char_boundaries(&text);
        let caret = boundaries[pick.index(boundaries.len())];
        let at = adjusted_caret(&text, caret).unwrap();
        prop_assert!(at >= caret);
        prop_assert!(text.is_char_boundary(at));
        // Grapheme boundary: re-adjusting is stable and no cluster is cut.
        prop_assert_eq!(adjusted_caret(&text, at).unwrap(), at);
        let clusters: BTreeSet<usize> =
            text.grapheme_indices(true).map(|(i, _)| i).chain([text.len()]).collect();
        prop_assert!(clusters.contains(&at));
        for link in internal_links(&text) {
            prop_assert!(!(link.span.start < at && at < link.span.end));
        }
    }
}
