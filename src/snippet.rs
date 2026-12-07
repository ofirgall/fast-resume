//! The part of a session's content a preview shows: the start, or the
//! stretch around the first match of the query's search terms.

use crate::model::Session;

/// At most about 6,000 characters: the start of the content, or from a little
/// before the earliest term the query matches.
pub fn preview_snippet(session: &Session, query: &str) -> String {
    if query.trim().is_empty() {
        return truncate_chars(&session.content, 6_000);
    }

    let terms = preview_terms(query);
    if terms.is_empty() {
        return truncate_chars(&session.content, 6_000);
    }

    let content_lc = session.content.to_ascii_lowercase();
    let mut best = None;
    for term in &terms {
        if let Some(pos) = content_lc.find(term.as_str()) {
            best = Some(best.map_or(pos, |current: usize| current.min(pos)));
        }
    }

    if let Some(pos) = best {
        let start = session.content[..pos]
            .char_indices()
            .rev()
            .nth(220)
            .map(|(idx, _)| idx)
            .unwrap_or(0);
        let end = session.content[pos..]
            .char_indices()
            .nth(5_000)
            .map(|(idx, _)| pos + idx)
            .unwrap_or(session.content.len());
        let mut snippet = String::new();
        if start > 0 {
            snippet.push_str("...\n");
        }
        snippet.push_str(&session.content[start..end]);
        if end < session.content.len() {
            snippet.push_str("\n...");
        }
        snippet
    } else {
        truncate_chars(&session.content, 6_000)
    }
}

/// The query's search words, lowercased, without filter keywords.
pub fn preview_terms(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .filter(|term| !is_search_filter_token(term))
        .map(|term| term.to_ascii_lowercase())
        .filter(|term| !term.is_empty())
        .collect()
}

fn is_search_filter_token(token: &str) -> bool {
    let token = token.strip_prefix('-').unwrap_or(token);
    ["agent:", "dir:", "date:", "account:"]
        .iter()
        .any(|prefix| token.starts_with(prefix))
}

fn truncate_chars(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        return value.to_string();
    }
    let mut out: String = value.chars().take(max).collect();
    out.push_str("\n...");
    out
}
