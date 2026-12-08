use std::collections::HashMap;
use std::env;
use std::path::Path;

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Session {
    pub id: String,
    pub agent: String,
    pub title: String,
    pub directory: String,
    pub timestamp: DateTime<Local>,
    pub content: String,
    pub message_count: usize,
    pub mtime: f64,
    pub yolo: bool,
    /// Account whose store holds the session; empty when the agent has one store.
    pub account: String,
}

impl Session {
    pub fn new(
        id: impl Into<String>,
        agent: impl Into<String>,
        title: impl Into<String>,
        directory: impl Into<String>,
        timestamp: DateTime<Local>,
        content: impl Into<String>,
        message_count: usize,
    ) -> Self {
        Self {
            id: id.into(),
            agent: agent.into(),
            title: title.into(),
            directory: directory.into(),
            timestamp,
            content: content.into(),
            message_count,
            mtime: 0.0,
            yolo: false,
            account: String::new(),
        }
    }

    pub fn display_directory(&self) -> String {
        let home = env::var("HOME").unwrap_or_default();
        if !home.is_empty() && self.directory.starts_with(&home) {
            format!("~{}", &self.directory[home.len()..])
        } else if self.directory.is_empty() {
            "n/a".to_string()
        } else {
            self.directory.clone()
        }
    }
}

/// Short names for directories, keyed by directory: each is its last path component,
/// with components before it added, one at a time, while another directory in the set
/// would end the same way (`~/a/api` and `~/b/api` become `a/api` and `b/api`). Paths
/// under the home directory count `~` as their first component; an empty directory is
/// `n/a`.
pub fn short_directories<'a>(
    directories: impl IntoIterator<Item = &'a str>,
) -> HashMap<String, String> {
    let home = env::var("HOME").unwrap_or_default();
    let mut paths: Vec<(&str, Vec<String>, usize)> = Vec::new();
    for directory in directories {
        if paths.iter().any(|(seen, ..)| *seen == directory) {
            continue;
        }
        let display = if !home.is_empty() && directory.starts_with(&home) {
            format!("~{}", &directory[home.len()..])
        } else {
            directory.to_string()
        };
        let parts: Vec<String> = display
            .split('/')
            .filter(|part| !part.is_empty())
            .map(str::to_string)
            .collect();
        paths.push((directory, parts, 1));
    }

    let suffix = |parts: &[String], depth: usize| -> String {
        parts[parts.len().saturating_sub(depth)..].join("/")
    };
    loop {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for (_, parts, depth) in &paths {
            *counts.entry(suffix(parts, *depth)).or_default() += 1;
        }
        let mut deepened = false;
        for (_, parts, depth) in &mut paths {
            if counts[&suffix(parts, *depth)] > 1 && *depth < parts.len() {
                *depth += 1;
                deepened = true;
            }
        }
        if !deepened {
            break;
        }
    }

    paths
        .into_iter()
        .map(|(directory, parts, depth)| {
            let name = if directory.is_empty() {
                "n/a".to_string()
            } else if parts.is_empty() {
                "/".to_string()
            } else if depth >= parts.len()
                && !parts[0].starts_with('~')
                && directory.starts_with('/')
            {
                format!("/{}", parts.join("/"))
            } else {
                suffix(&parts, depth)
            };
            (directory.to_string(), name)
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct RawAdapterStats {
    pub agent: &'static str,
    pub data_dir: String,
    pub available: bool,
    pub file_count: usize,
    pub total_bytes: u64,
}

pub fn truncate_title(text: &str, max_len: usize, word_break: bool) -> String {
    let text = text.trim();
    if text.chars().count() <= max_len {
        return text.to_string();
    }

    let mut truncated: String = text.chars().take(max_len).collect();
    if word_break && let Some((prefix, _)) = truncated.rsplit_once(' ') {
        truncated = prefix.to_string();
    }
    truncated.push_str("...");
    truncated
}

pub fn file_mtime_seconds(path: &Path) -> f64 {
    path.metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs_f64())
        .unwrap_or(0.0)
}

pub fn file_timestamp(path: &Path) -> DateTime<Local> {
    path.metadata()
        .and_then(|m| m.modified())
        .map(DateTime::<Local>::from)
        .unwrap_or_else(|_| Local::now())
}

pub fn sort_and_dedupe_sessions(sessions: Vec<Session>) -> Vec<Session> {
    let mut by_key: HashMap<(String, String), Session> = HashMap::new();
    for session in sessions {
        let key = (session.agent.clone(), session.id.clone());
        match by_key.get(&key) {
            Some(existing)
                if existing.mtime >= session.mtime
                    && existing.timestamp >= session.timestamp
                    && existing.content.len() >= session.content.len() => {}
            _ => {
                by_key.insert(key, session);
            }
        }
    }

    let mut sessions: Vec<_> = by_key.into_values().collect();
    sessions.sort_by_key(|session| std::cmp::Reverse(session.timestamp));
    sessions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_directories_add_parents_only_while_names_collide() {
        let names = short_directories([
            "/w/a/api", "/w/b/api", "/w/c/web", "/x/a/api", "", "/w/c/web",
        ]);
        assert_eq!(names["/w/c/web"], "web");
        assert_eq!(names["/w/b/api"], "b/api");
        assert_eq!(names["/w/a/api"], "/w/a/api");
        assert_eq!(names["/x/a/api"], "/x/a/api");
        assert_eq!(names[""], "n/a");
        assert_eq!(names.len(), 5);
    }

    #[test]
    fn short_directories_show_a_whole_path_from_its_root() {
        let names = short_directories(["/a/b", "/b", "/r/x/y/c", "/r/z/y/c"]);
        assert_eq!(names["/b"], "/b");
        assert_eq!(names["/a/b"], "/a/b");
        assert_eq!(names["/r/x/y/c"], "x/y/c");
        assert_eq!(names["/r/z/y/c"], "z/y/c");
    }
}
