//! Claude Code session stores, one per account.
//!
//! Claude Code keeps its history under one config directory
//! (`CLAUDE_CONFIG_DIR`, default `~/.claude`). claude-swap (`cswap`) runs each
//! of its accounts from its own profile directory,
//! `<backup root>/sessions/<number>-<slugified email>`, so a machine with
//! several accounts has several stores. When cswap profiles exist, every store
//! is scanned and each session remembers the account it belongs to: the
//! default store is the `default` account and each profile is its email.
//! Without cswap there is a single store and sessions carry no account.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use once_cell::sync::Lazy;
use serde_json::Value;

/// Account name of the default Claude store when cswap profiles exist.
pub const DEFAULT_ACCOUNT: &str = "default";

/// How a store's sessions are resumed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaudeLaunch {
    /// `claude` as inherited from the environment.
    Plain,
    /// `claude` with `CLAUDE_CONFIG_DIR` removed, for the default store when
    /// the environment points at another one.
    UnsetConfigDir,
    /// `cswap run <email> --`, so cswap prepares the account's profile.
    Cswap(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeRoot {
    /// The store's `projects` directory.
    pub projects_dir: PathBuf,
    /// Stored on each session and matched by `account:`; empty without cswap.
    pub account: String,
    /// Short name shown in the TUI: the cswap alias, else the email (see `email_label`); the
    /// default store's is the email it is logged in as, else `default`.
    pub label: String,
    pub launch: ClaudeLaunch,
}

static ROOTS: Lazy<Vec<ClaudeRoot>> = Lazy::new(discover);

/// The Claude stores of this machine, discovered once per process.
pub fn roots() -> &'static [ClaudeRoot] {
    &ROOTS
}

/// The accounts that can be filtered on, in display order. Empty when there is
/// only one store.
pub fn accounts() -> Vec<&'static ClaudeRoot> {
    roots()
        .iter()
        .filter(|root| !root.account.is_empty())
        .collect()
}

/// The short label of an account, for display.
pub fn label_for(account: &str) -> Option<&'static str> {
    if account.is_empty() {
        return None;
    }
    roots()
        .iter()
        .find(|root| root.account == account)
        .map(|root| root.label.as_str())
}

fn discover() -> Vec<ClaudeRoot> {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let config_dir = env::var("CLAUDE_CONFIG_DIR")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map(|value| expand_tilde(&value, &home));
    let cswap_root = cswap_backup_roots(&home)
        .into_iter()
        .find(|root| root.join("sessions").is_dir());
    discover_from(config_dir, &home, cswap_root.as_deref())
}

pub(crate) fn discover_from(
    config_dir: Option<PathBuf>,
    home: &Path,
    cswap_root: Option<&Path>,
) -> Vec<ClaudeRoot> {
    let default_dir = home.join(".claude");
    let profiles = cswap_root.map(cswap_profiles).unwrap_or_default();

    if profiles.is_empty() {
        return vec![ClaudeRoot {
            projects_dir: config_dir.unwrap_or(default_dir).join("projects"),
            account: String::new(),
            label: String::new(),
            launch: ClaudeLaunch::Plain,
        }];
    }

    let config_dir = config_dir.filter(|dir| !same_path(dir, &default_dir));
    let mut roots = Vec::new();
    // A CLAUDE_CONFIG_DIR that is neither ~/.claude nor a cswap profile is a
    // store of its own, resumed as the environment already selects it.
    if let Some(dir) = &config_dir
        && !profiles
            .iter()
            .any(|(profile, _, _)| same_path(dir, profile))
    {
        roots.push(ClaudeRoot {
            projects_dir: dir.join("projects"),
            account: String::new(),
            label: String::new(),
            launch: ClaudeLaunch::Plain,
        });
    }
    roots.push(ClaudeRoot {
        projects_dir: default_dir.join("projects"),
        account: DEFAULT_ACCOUNT.to_string(),
        label: default_login(home)
            .map(|email| email_label(&email))
            .unwrap_or_else(|| DEFAULT_ACCOUNT.to_string()),
        launch: if config_dir.is_some() {
            ClaudeLaunch::UnsetConfigDir
        } else {
            ClaudeLaunch::Plain
        },
    });
    for (dir, email, alias) in profiles {
        let label = alias.unwrap_or_else(|| email_label(&email));
        roots.push(ClaudeRoot {
            projects_dir: dir.join("projects"),
            account: email.clone(),
            label,
            launch: ClaudeLaunch::Cswap(email),
        });
    }
    roots
}

/// The email the default store is logged in as: the last account a plain `claude` logged
/// on with, from `~/.claude.json`. The store keeps no record of which account ran each of
/// its sessions, so its label names this one.
fn default_login(home: &Path) -> Option<String> {
    let text = fs::read_to_string(home.join(".claude.json")).ok()?;
    let json: Value = serde_json::from_str(&text).ok()?;
    json.get("oauthAccount")?
        .get("emailAddress")?
        .as_str()
        .filter(|email| !email.is_empty())
        .map(str::to_string)
}

/// Mail providers whose addresses are labelled by their local part alone: their domain
/// says nothing about the account, unlike a work domain.
const PERSONAL_MAIL_DOMAINS: &[&str] = &[
    "gmail.com",
    "googlemail.com",
    "outlook.com",
    "hotmail.com",
    "live.com",
    "msn.com",
    "icloud.com",
    "me.com",
    "mac.com",
    "yahoo.com",
    "proton.me",
    "protonmail.com",
    "pm.me",
    "aol.com",
    "gmx.com",
    "fastmail.com",
];

/// An account's label without a cswap alias: the local part of a personal mail
/// address (`me@gmail.com` is `me`), else the whole address (`me@corp.io`).
fn email_label(email: &str) -> String {
    match email.split_once('@') {
        Some((local, domain))
            if PERSONAL_MAIL_DOMAINS
                .iter()
                .any(|personal| domain.eq_ignore_ascii_case(personal)) =>
        {
            local.to_string()
        }
        _ => email.to_string(),
    }
}

/// cswap's backup root: `$XDG_DATA_HOME/claude-swap` or
/// `~/.local/share/claude-swap` on Linux, `~/.claude-swap-backup` elsewhere.
fn cswap_backup_roots(home: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(xdg) = env::var_os("XDG_DATA_HOME").map(PathBuf::from)
        && xdg.is_absolute()
    {
        roots.push(xdg.join("claude-swap"));
    }
    roots.push(home.join(".local").join("share").join("claude-swap"));
    roots.push(home.join(".claude-swap-backup"));
    roots
}

/// `(profile dir, email, alias)` for every cswap profile, by account number.
fn cswap_profiles(root: &Path) -> Vec<(PathBuf, String, Option<String>)> {
    let accounts = cswap_accounts(root);
    let Ok(entries) = fs::read_dir(root.join("sessions")) else {
        return Vec::new();
    };
    let mut profiles: Vec<(u64, PathBuf, String, Option<String>)> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let (number, slug) = name.split_once('-')?;
            let number_value = number.parse::<u64>().ok()?;
            let (email, alias) = match accounts.get(number) {
                Some((email, alias)) if !email.is_empty() => (email.clone(), alias.clone()),
                _ => (slug.to_string(), None),
            };
            Some((number_value, entry.path(), email, alias))
        })
        .collect();
    profiles.sort_by_key(|(number, ..)| *number);
    profiles
        .into_iter()
        .map(|(_, dir, email, alias)| (dir, email, alias))
        .collect()
}

/// Account number to `(email, alias)` from cswap's `sequence.json`.
fn cswap_accounts(root: &Path) -> HashMap<String, (String, Option<String>)> {
    let Some(data) = fs::read_to_string(root.join("sequence.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
    else {
        return HashMap::new();
    };
    let Some(accounts) = data.get("accounts").and_then(Value::as_object) else {
        return HashMap::new();
    };
    accounts
        .iter()
        .map(|(number, account)| {
            let email = account
                .get("email")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let alias = account
                .get("alias")
                .and_then(Value::as_str)
                .filter(|alias| !alias.trim().is_empty())
                .map(ToString::to_string);
            (number.clone(), (email, alias))
        })
        .collect()
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

fn expand_tilde(path: &str, home: &Path) -> PathBuf {
    if path == "~" {
        return home.to_path_buf();
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return home.join(rest);
    }
    PathBuf::from(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn cswap_fixture(home: &Path) -> PathBuf {
        let root = home.join(".claude-swap-backup");
        fs::create_dir_all(root.join("sessions/1-me_example.com")).unwrap();
        fs::create_dir_all(root.join("sessions/2-work_corp.io")).unwrap();
        fs::write(
            root.join("sequence.json"),
            r#"{"accounts":{"1":{"email":"me@example.com"},"2":{"email":"work@corp.io","alias":"work"}}}"#,
        )
        .unwrap();
        root
    }

    #[test]
    fn single_store_without_cswap() {
        let home = TempDir::new().unwrap();
        let roots = discover_from(None, home.path(), None);
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].projects_dir, home.path().join(".claude/projects"));
        assert_eq!(roots[0].account, "");
        assert_eq!(roots[0].launch, ClaudeLaunch::Plain);

        let custom = home.path().join("custom");
        let roots = discover_from(Some(custom.clone()), home.path(), None);
        assert_eq!(roots[0].projects_dir, custom.join("projects"));
    }

    #[test]
    fn cswap_profiles_become_accounts() {
        let home = TempDir::new().unwrap();
        let root = cswap_fixture(home.path());
        let roots = discover_from(None, home.path(), Some(&root));
        let accounts: Vec<_> = roots
            .iter()
            .map(|root| (root.account.as_str(), root.label.as_str(), &root.launch))
            .collect();
        assert_eq!(
            accounts,
            vec![
                ("default", "default", &ClaudeLaunch::Plain),
                (
                    "me@example.com",
                    "me@example.com",
                    &ClaudeLaunch::Cswap("me@example.com".into())
                ),
                (
                    "work@corp.io",
                    "work",
                    &ClaudeLaunch::Cswap("work@corp.io".into())
                ),
            ]
        );
        assert_eq!(
            roots[2].projects_dir,
            root.join("sessions/2-work_corp.io/projects")
        );
    }

    #[test]
    fn the_default_store_is_labelled_by_its_login() {
        let home = TempDir::new().unwrap();
        let root = cswap_fixture(home.path());
        fs::write(
            home.path().join(".claude.json"),
            r#"{"oauthAccount":{"emailAddress":"me@gmail.com"}}"#,
        )
        .unwrap();
        let roots = discover_from(None, home.path(), Some(&root));
        assert_eq!(roots[0].account, "default");
        assert_eq!(roots[0].label, "me");
    }

    #[test]
    fn personal_mail_is_labelled_by_its_local_part_and_other_mail_in_full() {
        assert_eq!(email_label("me@gmail.com"), "me");
        assert_eq!(email_label("me@GMail.com"), "me");
        assert_eq!(email_label("ofir@getdrift.ai"), "ofir@getdrift.ai");
        assert_eq!(email_label("2-me_corp.io"), "2-me_corp.io");
    }

    #[test]
    fn inside_a_cswap_profile_the_default_store_unsets_the_env() {
        let home = TempDir::new().unwrap();
        let root = cswap_fixture(home.path());
        let profile = root.join("sessions/1-me_example.com");
        let roots = discover_from(Some(profile), home.path(), Some(&root));
        assert_eq!(roots.len(), 3);
        assert_eq!(roots[0].account, "default");
        assert_eq!(roots[0].launch, ClaudeLaunch::UnsetConfigDir);
    }

    #[test]
    fn a_custom_config_dir_stays_its_own_store() {
        let home = TempDir::new().unwrap();
        let root = cswap_fixture(home.path());
        let custom = home.path().join("custom");
        let roots = discover_from(Some(custom.clone()), home.path(), Some(&root));
        assert_eq!(roots.len(), 4);
        assert_eq!(roots[0].projects_dir, custom.join("projects"));
        assert_eq!(roots[0].account, "");
        assert_eq!(roots[1].launch, ClaudeLaunch::UnsetConfigDir);
    }

    #[test]
    fn profiles_without_sequence_entries_use_the_directory_slug() {
        let home = TempDir::new().unwrap();
        let root = home.path().join(".claude-swap-backup");
        fs::create_dir_all(root.join("sessions/3-solo_mail.dev")).unwrap();
        let roots = discover_from(None, home.path(), Some(&root));
        assert_eq!(roots[1].account, "solo_mail.dev");
    }
}
