//! Where an Enter split cuts a body (#381 "Enter分割の同一性の採用契約", #404).
//!
//! Offsets are UTF-8 byte offsets into the Markdown body. The DTO unit (UTF-16 or other) is
//! decided by the command boundary (#385) and converted there; core never guesses it.
//!
//! The caret is only moved forward, never backward:
//! - a caret inside internal link syntax moves to the end of that link;
//! - a caret inside a grapheme cluster (combining marks, emoji sequences, CRLF) moves to the end
//!   of that cluster.
//!
//! IME composition is a View concern: Enter during composition only commits and never reaches
//! this function.
use super::markdown_links::internal_links;
use unicode_segmentation::GraphemeCursor;

/// What Enter does to an ordinary Block body at a given caret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitPoint {
    /// Caret at the start of a non-empty body: insert an empty Block before, keep the original.
    Start,
    /// Caret at the end (or the body is empty): keep the original, create an empty Block below.
    End,
    /// Split at this byte offset: the text before stays with the original ID.
    Middle(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CaretError {
    #[error("caret {caret} is past the end of a {len}-byte body")]
    OutOfRange { caret: usize, len: usize },
    #[error("caret {caret} is not on a UTF-8 character boundary")]
    NotCharBoundary { caret: usize },
}

/// Classifies Enter at `caret` after moving it out of link syntax and grapheme clusters.
pub fn split_point(markdown: &str, caret: usize) -> Result<SplitPoint, CaretError> {
    let at = adjusted_caret(markdown, caret)?;
    Ok(if at == markdown.len() {
        SplitPoint::End
    } else if at == 0 {
        SplitPoint::Start
    } else {
        SplitPoint::Middle(at)
    })
}

/// The caret after the forward adjustments. Repeats until stable because the end of a link may
/// sit inside a grapheme cluster (a combining mark after `)`), and the end of a cluster inside
/// a later link. Each step moves strictly forward, so the loop ends.
pub fn adjusted_caret(markdown: &str, caret: usize) -> Result<usize, CaretError> {
    if caret > markdown.len() {
        return Err(CaretError::OutOfRange {
            caret,
            len: markdown.len(),
        });
    }
    if !markdown.is_char_boundary(caret) {
        return Err(CaretError::NotCharBoundary { caret });
    }
    let links: Vec<_> = internal_links(markdown)
        .into_iter()
        .map(|link| link.span)
        .collect();
    let mut at = caret;
    loop {
        let after_link = links
            .iter()
            .filter(|span| span.start < at && at < span.end)
            .map(|span| span.end)
            .max()
            .unwrap_or(at);
        let after_cluster = grapheme_end(markdown, after_link);
        if after_cluster == at {
            return Ok(at);
        }
        at = after_cluster;
    }
}

/// `at` itself when it is a grapheme boundary, otherwise the end of the enclosing cluster.
fn grapheme_end(text: &str, at: usize) -> usize {
    let mut cursor = GraphemeCursor::new(at, text.len(), true);
    match cursor.is_boundary(text, 0) {
        Ok(true) => at,
        // The whole text is supplied as one chunk, so no further context is ever requested.
        Ok(false) | Err(_) => {
            let mut cursor = GraphemeCursor::new(at, text.len(), true);
            cursor
                .next_boundary(text, 0)
                .ok()
                .flatten()
                .unwrap_or(text.len())
        }
    }
}
