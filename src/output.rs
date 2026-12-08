use std::io::{self, Write};

use anyhow::Result;
use serde::Serialize;

use crate::adapters::adapter_for;
use crate::model::{Session, short_directories};
use crate::snippet::preview_snippet;

pub const DEFAULT_LIST_LIMIT: usize = 50;
pub const LIST_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Serialize)]
struct SessionOutput<'a> {
    id: &'a str,
    agent: &'a str,
    title: &'a str,
    directory: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    account: &'a str,
    /// The account's short name, as the TUI shows it.
    #[serde(skip_serializing_if = "Option::is_none")]
    account_label: Option<&'static str>,
    timestamp: &'a chrono::DateTime<chrono::Local>,
    message_count: usize,
    resume_command: Vec<String>,
    /// The preview text for the query, with `--snippet`.
    #[serde(skip_serializing_if = "Option::is_none")]
    snippet: Option<String>,
}

impl<'a> SessionOutput<'a> {
    fn new(session: &'a Session, force_yolo: bool, snippet_for: Option<&str>) -> Self {
        let resume_command = adapter_for(&session.agent)
            .map(|adapter| adapter.resume_command(session, force_yolo || session.yolo))
            .unwrap_or_default();
        Self {
            id: &session.id,
            agent: &session.agent,
            title: &session.title,
            directory: &session.directory,
            account: &session.account,
            account_label: crate::claude_accounts::label_for(&session.account),
            timestamp: &session.timestamp,
            message_count: session.message_count,
            resume_command,
            snippet: snippet_for.map(|query| preview_snippet(session, query)),
        }
    }
}

#[derive(Debug, Serialize)]
struct PaginationMeta {
    state: PaginationState,
    total: usize,
    offset: usize,
    limit: usize,
    returned: usize,
    next_offset: Option<usize>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum PaginationState {
    More,
    Complete,
    PastEnd,
}

#[derive(Debug, Serialize)]
struct SessionListOutput<'a> {
    schema_version: u32,
    sessions: Vec<SessionOutput<'a>>,
    meta: PaginationMeta,
}

pub fn print_sessions_json(
    sessions: &[Session],
    total: usize,
    offset: usize,
    limit: usize,
    force_yolo: bool,
    snippet_for: Option<&str>,
) -> Result<()> {
    let returned = sessions.len();
    let has_more = offset.saturating_add(returned) < total;
    let state = if total > 0 && offset >= total {
        PaginationState::PastEnd
    } else if has_more {
        PaginationState::More
    } else {
        PaginationState::Complete
    };
    let output = SessionListOutput {
        schema_version: LIST_SCHEMA_VERSION,
        sessions: sessions
            .iter()
            .map(|session| SessionOutput::new(session, force_yolo, snippet_for))
            .collect(),
        meta: PaginationMeta {
            state,
            total,
            offset,
            limit,
            returned,
            next_offset: has_more.then_some(offset.saturating_add(returned)),
        },
    };

    let stdout = io::stdout();
    let mut writer = stdout.lock();
    serde_json::to_writer(&mut writer, &output)?;
    writeln!(writer)?;
    Ok(())
}

pub fn print_sessions_table(sessions: &[Session], total: usize, offset: usize) {
    if sessions.is_empty() {
        println!("No sessions found.");
        return;
    }

    println!("{:<15}  {:<52}  {:<38}  ID", "Agent", "Title", "Directory");
    println!("{}", "-".repeat(124));
    let short_dirs = short_directories(sessions.iter().map(|session| session.directory.as_str()));
    for session in sessions {
        println!(
            "{:<15}  {:<52}  {:<38}  {}",
            session.agent,
            truncate_for_terminal(&session.title, 52),
            truncate_for_terminal(&short_dirs[&session.directory], 38),
            session.id
        );
    }

    if offset == 0 {
        println!("\nShowing {} of {} sessions", sessions.len(), total);
    } else {
        println!(
            "\nShowing {}-{} of {} sessions",
            offset + 1,
            offset + sessions.len(),
            total
        );
    }
    let next_offset = offset + sessions.len();
    if next_offset < total {
        eprintln!("More sessions available; continue with --offset {next_offset}");
    }
}

fn truncate_for_terminal(value: &str, width: usize) -> String {
    if value.chars().count() <= width {
        return value.to_string();
    }
    let keep = width.saturating_sub(3);
    let mut out: String = value.chars().take(keep).collect();
    out.push_str("...");
    out
}

#[cfg(test)]
mod tests {
    use chrono::Local;

    use super::*;

    #[test]
    fn pagination_state_distinguishes_boundaries() {
        let session = Session::new("id", "codex", "Title", "/repo", Local::now(), "content", 1);

        let json = serde_json::to_value(SessionListOutput {
            schema_version: LIST_SCHEMA_VERSION,
            sessions: vec![SessionOutput::new(&session, false, None)],
            meta: PaginationMeta {
                state: PaginationState::More,
                total: 2,
                offset: 0,
                limit: 1,
                returned: 1,
                next_offset: Some(1),
            },
        })
        .unwrap();

        assert_eq!(json["schema_version"], 1);
        assert_eq!(json["meta"]["state"], "more");
        assert_eq!(json["meta"]["next_offset"], 1);
        assert!(json["sessions"][0].get("content").is_none());
        assert!(json["sessions"][0].get("mtime").is_none());
        assert!(json["sessions"][0].get("yolo").is_none());
        assert!(json["sessions"][0].get("snippet").is_none());
    }

    #[test]
    fn snippet_starts_near_the_first_match() {
        let content = format!("» {}\n\n  the needle is here", "hay ".repeat(400));
        let session = Session::new("id", "claude", "Title", "/repo", Local::now(), content, 2);

        let output = SessionOutput::new(&session, false, Some("account:me needle"));
        let snippet = output.snippet.unwrap();
        assert!(snippet.starts_with("...\n"));
        assert!(snippet.ends_with("the needle is here"));
        assert!(snippet.len() < 1_000);

        let output = SessionOutput::new(&session, false, Some(""));
        assert!(output.snippet.unwrap().starts_with("» hay"));
    }
}
