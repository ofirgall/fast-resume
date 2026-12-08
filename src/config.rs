use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use once_cell::sync::Lazy;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const INDEX_SCHEMA_VERSION: u32 = 30;

pub const AGENT_ORDER: [&str; 14] = [
    "antigravity",
    "claude",
    "codex",
    "copilot-cli",
    "crush",
    "cursor",
    "fx",
    "grok",
    "hermes",
    "kimi",
    "opencode",
    "pi",
    "vibe",
    "copilot-vscode",
];

#[derive(Debug, Clone, Copy)]
pub struct AgentConfig {
    pub name: &'static str,
    pub badge: &'static str,
    pub color: ratatui::style::Color,
    pub light_color: ratatui::style::Color,
}

pub static AGENTS: Lazy<HashMap<&'static str, AgentConfig>> = Lazy::new(|| {
    HashMap::from([
        (
            "antigravity",
            AgentConfig {
                name: "antigravity",
                badge: "agy",
                color: ratatui::style::Color::Rgb(66, 133, 244),
                light_color: ratatui::style::Color::Rgb(45, 100, 200),
            },
        ),
        (
            "claude",
            AgentConfig {
                name: "claude",
                badge: "claude",
                color: ratatui::style::Color::Rgb(232, 123, 53),
                light_color: ratatui::style::Color::Rgb(180, 80, 20),
            },
        ),
        (
            "codex",
            AgentConfig {
                name: "codex",
                badge: "codex",
                color: ratatui::style::Color::Rgb(0, 166, 126),
                light_color: ratatui::style::Color::Rgb(0, 115, 85),
            },
        ),
        (
            "cursor",
            AgentConfig {
                name: "cursor",
                badge: "cursor",
                color: ratatui::style::Color::Rgb(255, 255, 255),
                light_color: ratatui::style::Color::Rgb(30, 30, 30),
            },
        ),
        (
            "fx",
            AgentConfig {
                name: "fx",
                badge: "fx",
                color: ratatui::style::Color::Rgb(255, 255, 255),
                light_color: ratatui::style::Color::Rgb(0, 0, 0),
            },
        ),
        (
            "grok",
            AgentConfig {
                name: "grok",
                badge: "grok",
                color: ratatui::style::Color::Rgb(255, 255, 255),
                light_color: ratatui::style::Color::Rgb(30, 30, 30),
            },
        ),
        (
            "hermes",
            AgentConfig {
                name: "hermes",
                badge: "hermes",
                color: ratatui::style::Color::Rgb(255, 191, 0),
                light_color: ratatui::style::Color::Rgb(169, 126, 16),
            },
        ),
        (
            "kimi",
            AgentConfig {
                name: "kimi",
                badge: "kimi",
                color: ratatui::style::Color::Rgb(56, 189, 248),
                light_color: ratatui::style::Color::Rgb(0, 105, 165),
            },
        ),
        (
            "opencode",
            AgentConfig {
                name: "opencode",
                badge: "opencode",
                color: ratatui::style::Color::Rgb(207, 206, 205),
                light_color: ratatui::style::Color::Rgb(65, 65, 65),
            },
        ),
        (
            "pi",
            AgentConfig {
                name: "pi",
                badge: "pi",
                color: ratatui::style::Color::Rgb(151, 118, 255),
                light_color: ratatui::style::Color::Rgb(100, 70, 195),
            },
        ),
        (
            "vibe",
            AgentConfig {
                name: "vibe",
                badge: "vibe",
                color: ratatui::style::Color::Rgb(255, 107, 53),
                light_color: ratatui::style::Color::Rgb(190, 65, 25),
            },
        ),
        (
            "crush",
            AgentConfig {
                name: "crush",
                badge: "crush",
                color: ratatui::style::Color::Rgb(107, 81, 255),
                light_color: ratatui::style::Color::Rgb(85, 60, 190),
            },
        ),
        (
            "copilot-cli",
            AgentConfig {
                name: "copilot-cli",
                badge: "copilot",
                color: ratatui::style::Color::Rgb(156, 163, 175),
                light_color: ratatui::style::Color::Rgb(75, 80, 90),
            },
        ),
        (
            "copilot-vscode",
            AgentConfig {
                name: "copilot-vscode",
                badge: "vscode",
                color: ratatui::style::Color::Rgb(0, 122, 204),
                light_color: ratatui::style::Color::Rgb(0, 90, 160),
            },
        ),
    ])
});

pub fn is_agent(value: &str) -> bool {
    AGENT_ORDER.contains(&value)
}

pub fn home_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

pub fn cache_dir() -> PathBuf {
    cache_dir_from(
        env::var_os("XDG_CACHE_HOME").map(PathBuf::from),
        &home_dir(),
    )
}

fn cache_dir_from(xdg_cache_home: Option<PathBuf>, home: &Path) -> PathBuf {
    xdg_cache_home
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join(".cache"))
        .join("fast-resume")
}

/// Defaults read from `config.toml`, each the same as its command-line flag.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Resume Claude sessions inside KoalaVim (`--kv`).
    pub kv: bool,
    /// Resume with auto-approve flags where supported (`--yolo`).
    pub yolo: bool,
    /// Resume without auto-approve flags and skip the yolo dialog (`--no-yolo`).
    pub no_yolo: bool,
}

/// `$XDG_CONFIG_HOME/fast-resume/config.toml`, or `~/.config/fast-resume/config.toml`.
pub fn config_file() -> PathBuf {
    config_file_from(
        env::var_os("XDG_CONFIG_HOME").map(PathBuf::from),
        &home_dir(),
    )
}

fn config_file_from(xdg_config_home: Option<PathBuf>, home: &Path) -> PathBuf {
    xdg_config_home
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join(".config"))
        .join("fast-resume")
        .join("config.toml")
}

/// The settings in `path`; defaults when the file does not exist.
pub fn load_settings(path: &Path) -> anyhow::Result<Settings> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
        Err(err) => {
            return Err(
                anyhow::Error::new(err).context(format!("failed to read {}", path.display()))
            );
        }
    };
    let settings: Settings = toml::from_str(&text)
        .map_err(|err| anyhow::anyhow!("invalid config {}: {err}", path.display()))?;
    if settings.yolo && settings.no_yolo {
        anyhow::bail!(
            "invalid config {}: yolo and no_yolo are both set",
            path.display()
        );
    }
    Ok(settings)
}

pub fn index_dir() -> PathBuf {
    cache_dir().join("tantivy_index")
}

fn codex_home() -> PathBuf {
    env_path("CODEX_HOME").unwrap_or_else(|| home_dir().join(".codex"))
}

pub fn codex_dir() -> PathBuf {
    codex_home().join("sessions")
}

pub fn codex_session_index_file() -> PathBuf {
    codex_home().join("session_index.jsonl")
}

pub fn antigravity_dir() -> PathBuf {
    home_dir().join(".gemini").join("antigravity-cli")
}

pub fn cursor_chats_dir() -> PathBuf {
    home_dir().join(".cursor").join("chats")
}

pub fn cursor_projects_dir() -> PathBuf {
    home_dir().join(".cursor").join("projects")
}

pub fn fx_sessions_dir() -> PathBuf {
    env_path("FX_HOME")
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home_dir().join(".fx"))
        .join("sessions")
}

pub fn grok_sessions_dir() -> PathBuf {
    env_path("GROK_HOME")
        .unwrap_or_else(|| home_dir().join(".grok"))
        .join("sessions")
}

pub fn hermes_dir() -> PathBuf {
    env_path("HERMES_HOME").unwrap_or_else(|| home_dir().join(".hermes"))
}

pub fn hermes_db() -> PathBuf {
    hermes_dir().join("state.db")
}

pub fn kimi_sessions_dir() -> PathBuf {
    env_path("KIMI_CODE_HOME")
        .unwrap_or_else(|| home_dir().join(".kimi-code"))
        .join("sessions")
}

fn data_home() -> PathBuf {
    env_path("XDG_DATA_HOME")
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home_dir().join(".local").join("share"))
}

pub fn opencode_dir() -> PathBuf {
    data_home().join("opencode")
}

/// Pi's session store, and whether it is a custom one.
pub fn pi_sessions_dir() -> (PathBuf, bool) {
    if let Some(path) = env_path("PI_CODING_AGENT_SESSION_DIR") {
        return (path, true);
    }

    let agent_dir = pi_agent_dir();
    let settings_path = agent_dir.join("settings.json");
    if let Ok(settings_bytes) = fs::read(settings_path)
        && let Ok(settings) = serde_json::from_slice::<Value>(&settings_bytes)
        && let Some(session_dir) = settings
            .get("sessionDir")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
    {
        return (expand_tilde(session_dir), true);
    }

    (agent_dir.join("sessions"), false)
}

fn pi_agent_dir() -> PathBuf {
    env_path("PI_CODING_AGENT_DIR").unwrap_or_else(|| home_dir().join(".pi").join("agent"))
}

fn env_path(name: &str) -> Option<PathBuf> {
    env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map(|value| expand_tilde(&value))
}

fn expand_tilde(path: &str) -> PathBuf {
    if path == "~" {
        return home_dir();
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return home_dir().join(rest);
    }
    PathBuf::from(path)
}

pub fn opencode_db() -> PathBuf {
    opencode_dir().join("opencode.db")
}

pub fn opencode_legacy_dir() -> PathBuf {
    opencode_dir().join("storage")
}

pub fn vibe_dir() -> PathBuf {
    env_path("VIBE_HOME")
        .unwrap_or_else(|| home_dir().join(".vibe"))
        .join("logs")
        .join("session")
}

pub fn crush_projects_file() -> PathBuf {
    env_path("CRUSH_GLOBAL_DATA")
        .unwrap_or_else(|| data_home().join("crush"))
        .join("projects.json")
}

pub fn copilot_dir() -> PathBuf {
    env_path("COPILOT_HOME")
        .unwrap_or_else(|| home_dir().join(".copilot"))
        .join("session-state")
}

pub fn vscode_storage_dir() -> PathBuf {
    if cfg!(target_os = "macos") {
        home_dir()
            .join("Library")
            .join("Application Support")
            .join("Code")
    } else {
        home_dir().join(".config").join("Code")
    }
}

pub fn vscode_empty_window_chat_dir() -> PathBuf {
    vscode_storage_dir()
        .join("User")
        .join("globalStorage")
        .join("emptyWindowChatSessions")
}

pub fn vscode_workspace_storage_dir() -> PathBuf {
    vscode_storage_dir().join("User").join("workspaceStorage")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_file_follows_absolute_xdg_config_home() {
        let home = Path::new("/home/me");
        assert_eq!(
            config_file_from(Some("/xdg".into()), home),
            PathBuf::from("/xdg/fast-resume/config.toml")
        );
        assert_eq!(
            config_file_from(Some("relative".into()), home),
            PathBuf::from("/home/me/.config/fast-resume/config.toml")
        );
    }

    #[test]
    fn load_settings_reads_flags_and_defaults_when_missing() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("config.toml");
        assert_eq!(load_settings(&path).unwrap(), Settings::default());

        fs::write(&path, "kv = true\nno_yolo = true\n").unwrap();
        assert_eq!(
            load_settings(&path).unwrap(),
            Settings {
                kv: true,
                yolo: false,
                no_yolo: true
            }
        );

        fs::write(&path, "kvv = true\n").unwrap();
        assert!(load_settings(&path).is_err());
        fs::write(&path, "yolo = true\nno_yolo = true\n").unwrap();
        assert!(load_settings(&path).is_err());
    }

    #[test]
    fn agent_order_is_alphabetical_by_visible_badge() {
        let badges: Vec<_> = AGENT_ORDER
            .iter()
            .map(|agent| AGENTS.get(agent).expect("known agent").badge)
            .collect();
        let mut sorted = badges.clone();
        sorted.sort_unstable();

        assert_eq!(badges, sorted);
    }

    #[test]
    fn expands_pi_tilde_paths() {
        assert_eq!(expand_tilde("~"), home_dir());
        assert_eq!(
            expand_tilde("~/pi-sessions"),
            home_dir().join("pi-sessions")
        );
    }
}
