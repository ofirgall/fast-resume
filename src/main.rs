use std::env;
use std::io;
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use clap::{Parser, ValueEnum};
use fast_resume::adapters::all_adapters;
use fast_resume::config::{Settings, VERSION, config_file, index_dir, is_agent, load_settings};
use fast_resume::index::SessionIndex;
use fast_resume::output::{DEFAULT_LIST_LIMIT, print_sessions_json, print_sessions_table};
use fast_resume::search::SearchEngine;
use fast_resume::stats::print_stats;
use fast_resume::tui::{ThemeMode, TuiExit, run_tui};

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
enum ImageProtocolArg {
    Auto,
    Kitty,
    Sixel,
    Iterm2,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq, ValueEnum)]
enum ThemeArg {
    Auto,
    Dark,
    Light,
}

#[derive(Debug, Parser)]
#[command(name = "fr", version = VERSION, about = "Search and resume coding agent sessions")]
struct Args {
    /// Search query.
    query: Option<String>,

    /// Filter by agent.
    #[arg(short, long, value_parser = validate_agent)]
    agent: Option<String>,

    /// Filter by directory substring.
    #[arg(short, long)]
    directory: Option<String>,

    /// Only sessions started in the current directory or below it (`-d "$PWD"`).
    #[arg(long, conflicts_with_all = ["directory", "current_repo"])]
    current_dir: bool,

    /// Only sessions started in the current git repository (its top-level directory or
    /// below it).
    #[arg(long, conflicts_with = "directory")]
    current_repo: bool,

    /// List sessions to stdout instead of opening the TUI.
    #[arg(long = "list", visible_alias = "no-tui")]
    list_only: bool,

    /// Output a stable JSON session list instead of opening the TUI.
    #[arg(long, conflicts_with = "stats")]
    json: bool,

    /// Add each session's preview text for the query to JSON output (`snippet`):
    /// the start of the conversation, or the stretch around the first match.
    #[arg(long, requires = "json")]
    snippet: bool,

    /// Maximum sessions to return in list or JSON output.
    #[arg(long, value_parser = parse_positive_usize, conflicts_with = "all")]
    limit: Option<usize>,

    /// Skip this many matching sessions in list or JSON output.
    #[arg(long)]
    offset: Option<usize>,

    /// Return all matching sessions from the requested offset.
    #[arg(long)]
    all: bool,

    /// Serve the existing index without scanning for session changes.
    #[arg(long)]
    no_refresh: bool,

    /// Force a fresh session scan and rebuild the Tantivy index.
    #[arg(long)]
    rebuild: bool,

    /// Show index/session statistics.
    #[arg(long)]
    stats: bool,

    /// Print concise instructions for coding agents.
    #[arg(long)]
    agent_context: bool,

    /// Write the chosen session's resume command and directory to FILE as JSON
    /// (`{"command": [...], "directory": "..."}`) instead of running it, for a
    /// launcher that opens the session somewhere else. Quitting writes nothing.
    #[arg(long, value_name = "FILE")]
    emit_resume: Option<std::path::PathBuf>,

    /// Resume sessions with auto-approve/skip-permissions flags where supported.
    #[arg(long, conflicts_with = "no_yolo")]
    yolo: bool,

    /// Resume without auto-approve flags and never ask (no yolo dialog), unless the
    /// session itself recorded auto-approve.
    #[arg(long)]
    no_yolo: bool,

    /// Resume Claude sessions inside KoalaVim as its AI sidekick (`kv --ai -- ...`).
    #[arg(long)]
    kv: bool,

    /// Retained as a hidden no-op for compatibility with the Python CLI.
    #[arg(long = "no-version-check", hide = true)]
    _no_version_check: bool,

    /// Select a TUI color theme.
    #[arg(
        long,
        value_enum,
        env = "FAST_RESUME_THEME",
        default_value_t = ThemeArg::Auto
    )]
    theme: ThemeArg,

    /// Render agent PNGs in the preview pane (enabled by default when supported).
    #[arg(long)]
    images: bool,

    /// Disable agent PNGs in the TUI.
    #[arg(long, conflicts_with = "images")]
    no_images: bool,

    /// Force a terminal image protocol for --images.
    #[arg(long, value_enum, default_value_t = ImageProtocolArg::Auto)]
    image_protocol: ImageProtocolArg,
}

fn main() -> Result<()> {
    let mut args = Args::parse();
    apply_settings(&mut args, load_settings(&config_file())?);
    if args.current_dir {
        let cwd = env::current_dir().context("failed to read the current directory")?;
        args.directory = Some(cwd.to_string_lossy().into_owned());
    } else if args.current_repo {
        args.directory = Some(current_repo_root()?);
    }
    if args.agent_context {
        print!("{}", include_str!("../skills/fast-resume/SKILL.md"));
        return Ok(());
    }
    validate_pagination_args(&args)?;
    let query = args.query.clone().unwrap_or_default();

    if args.rebuild {
        let start = Instant::now();
        let index = SessionIndex::open_default()?;
        let sessions = SessionIndex::scan_all_sessions();
        let summary = index
            .rebuild(sessions)
            .context("failed to rebuild Tantivy index")?;
        eprintln!(
            "Indexed {} sessions in {:.1}ms ({})",
            summary.sessions,
            start.elapsed().as_secs_f64() * 1000.0,
            index_dir().display()
        );
        if !args.list_only && !args.json && query.is_empty() && !args.stats {
            return Ok(());
        }
    }

    if args.stats {
        let index = refreshed_index(args.no_refresh)?;
        let stats = index.stats_for(args.agent.as_deref(), args.directory.as_deref())?;
        if stats.total_sessions == 0 {
            println!("No sessions indexed.");
            return Ok(());
        }
        let raw_stats: Vec<_> = all_adapters()
            .into_iter()
            .filter(|adapter| {
                args.agent
                    .as_deref()
                    .is_none_or(|agent| adapter.name() == agent)
            })
            .map(|adapter| adapter.raw_stats())
            .collect();
        print_stats(&stats, &raw_stats);
        return Ok(());
    }

    if args.list_only || args.json {
        let index = refreshed_index(args.no_refresh)?;
        let engine = SearchEngine::from_index(index);
        let total = engine
            .count_result(&query, args.agent.as_deref(), args.directory.as_deref())
            .context("search failed")?;
        let offset = args.offset.unwrap_or(0);
        let limit = if args.all {
            total.saturating_sub(offset)
        } else {
            args.limit.unwrap_or(DEFAULT_LIST_LIMIT)
        };
        let results = engine
            .search_result_with_offset(
                &query,
                args.agent.as_deref(),
                args.directory.as_deref(),
                offset,
                limit,
            )
            .context("search failed")?;
        if args.json {
            print_sessions_json(
                &results,
                total,
                offset,
                limit,
                args.yolo,
                args.snippet.then_some(query.as_str()),
            )?;
        } else {
            print_sessions_table(&results, total, offset);
        }
        return Ok(());
    }

    let image_protocol = if args.no_images {
        None
    } else {
        Some(args.image_protocol.into())
    };

    match run_tui(
        query,
        args.agent,
        args.directory,
        args.yolo,
        !args.no_yolo,
        image_protocol,
        args.theme.into(),
    )? {
        TuiExit::Quit => Ok(()),
        TuiExit::Resume { command, directory } => {
            let command = if args.kv {
                kv_ai_command(command)
            } else {
                command
            };
            match args.emit_resume {
                Some(path) => emit_resume(&path, &command, &directory),
                None => exec_resume(command, directory),
            }
        }
    }
}

/// Wrap a Claude resume command in `kv --ai --`, KoalaVim as the session's parent. The
/// account carries over: `cswap run <account> -- ...` becomes `cswap <account> ...`, and
/// `env -u CLAUDE_CONFIG_DIR claude ...` (the default store) becomes plain `claude ...`.
/// Other agents' commands are returned unchanged.
fn kv_ai_command(command: Vec<String>) -> Vec<String> {
    let is = |i: usize, word: &str| command.get(i).is_some_and(|w| w == word);
    let claude: Vec<String> = if is(0, "cswap") && is(1, "run") && is(3, "--") {
        ["cswap".to_string(), command[2].clone()]
            .into_iter()
            .chain(command[4..].iter().cloned())
            .collect()
    } else if is(0, "env") && is(1, "-u") && is(2, "CLAUDE_CONFIG_DIR") && is(3, "claude") {
        command[3..].to_vec()
    } else if is(0, "claude") {
        command
    } else {
        return command;
    };
    ["kv", "--ai", "--"]
        .into_iter()
        .map(String::from)
        .chain(claude)
        .collect()
}

/// The top-level directory of the git repository the current directory is in.
fn current_repo_root() -> Result<String> {
    let output = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .context("failed to run git")?;
    if !output.status.success() {
        bail!("--current-repo: the current directory is not inside a git repository");
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Fill in the config file's defaults; a yolo flag on the command line beats either yolo
/// setting.
fn apply_settings(args: &mut Args, settings: Settings) {
    args.kv |= settings.kv;
    if !args.yolo && !args.no_yolo {
        args.yolo = settings.yolo;
        args.no_yolo = settings.no_yolo;
    }
}

fn emit_resume(path: &std::path::Path, command: &[String], directory: &str) -> Result<()> {
    let json = serde_json::json!({ "command": command, "directory": directory });
    std::fs::write(path, format!("{json}\n"))
        .with_context(|| format!("failed to write {}", path.display()))
}

impl From<ThemeArg> for ThemeMode {
    fn from(value: ThemeArg) -> Self {
        match value {
            ThemeArg::Auto => Self::Auto,
            ThemeArg::Dark => Self::Dark,
            ThemeArg::Light => Self::Light,
        }
    }
}

impl From<ImageProtocolArg> for fast_resume::tui::ImageProtocol {
    fn from(value: ImageProtocolArg) -> Self {
        match value {
            ImageProtocolArg::Auto => Self::Auto,
            ImageProtocolArg::Kitty => Self::Kitty,
            ImageProtocolArg::Sixel => Self::Sixel,
            ImageProtocolArg::Iterm2 => Self::Iterm2,
        }
    }
}

fn validate_agent(value: &str) -> std::result::Result<String, String> {
    if is_agent(value) {
        Ok(value.to_string())
    } else {
        Err(format!("unknown agent: {value}"))
    }
}

fn parse_positive_usize(value: &str) -> std::result::Result<usize, String> {
    let value = value
        .parse::<usize>()
        .map_err(|_| "must be a positive integer".to_string())?;
    if value == 0 {
        return Err("must be greater than zero".to_string());
    }
    Ok(value)
}

fn validate_pagination_args(args: &Args) -> Result<()> {
    if (args.limit.is_some() || args.offset.is_some() || args.all) && !(args.json || args.list_only)
    {
        bail!("--limit, --offset, and --all require --json, --list, or --no-tui");
    }
    if args.no_refresh && !(args.json || args.list_only || args.stats) {
        bail!("--no-refresh requires --json, --list, --no-tui, or --stats");
    }
    Ok(())
}

fn refreshed_index(no_refresh: bool) -> Result<SessionIndex> {
    let index = SessionIndex::open_default()?;
    if no_refresh {
        return Ok(index);
    }
    index.refresh_incremental_notify(|| {
        eprintln!(
            "Waiting for another fr process to finish refreshing; pass --no-refresh to search the current index."
        );
    })?;
    Ok(index)
}

fn exec_resume(command: Vec<String>, directory: String) -> Result<()> {
    let mut backend = ProcessExecBackend;
    exec_resume_with(&mut backend, command, directory)
}

trait ExecBackend {
    fn set_current_dir(&mut self, directory: &str) -> io::Result<()>;
    fn exec(&mut self, command: &[String]) -> io::Error;
}

struct ProcessExecBackend;

impl ExecBackend for ProcessExecBackend {
    fn set_current_dir(&mut self, directory: &str) -> io::Result<()> {
        env::set_current_dir(directory)
    }

    fn exec(&mut self, command: &[String]) -> io::Error {
        Command::new(&command[0]).args(&command[1..]).exec()
    }
}

fn exec_resume_with(
    backend: &mut impl ExecBackend,
    command: Vec<String>,
    directory: String,
) -> Result<()> {
    if command.is_empty() {
        bail!("selected session has no resume command");
    }
    if !directory.is_empty() {
        backend
            .set_current_dir(&directory)
            .with_context(|| format!("failed to change directory to {directory}"))?;
    }

    let err = backend.exec(&command);
    Err(err).with_context(|| format!("failed to exec {}", command[0]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct RecordingExec {
        directories: Vec<String>,
        commands: Vec<Vec<String>>,
    }

    impl ExecBackend for RecordingExec {
        fn set_current_dir(&mut self, directory: &str) -> io::Result<()> {
            self.directories.push(directory.to_string());
            Ok(())
        }

        fn exec(&mut self, command: &[String]) -> io::Error {
            self.commands.push(command.to_vec());
            io::Error::new(io::ErrorKind::NotFound, "missing command")
        }
    }

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn settings_fill_defaults_and_command_line_yolo_wins() {
        let settings = Settings {
            kv: true,
            yolo: false,
            no_yolo: true,
        };
        let mut args = Args::parse_from(["fr"]);
        apply_settings(&mut args, settings);
        assert!(args.kv && args.no_yolo && !args.yolo);

        let mut args = Args::parse_from(["fr", "--yolo"]);
        apply_settings(&mut args, settings);
        assert!(args.yolo && !args.no_yolo);
    }

    #[test]
    fn kv_ai_command_wraps_claude_launches_and_keeps_others() {
        assert_eq!(
            kv_ai_command(words("claude --resume abc")),
            words("kv --ai -- claude --resume abc")
        );
        assert_eq!(
            kv_ai_command(words("env -u CLAUDE_CONFIG_DIR claude --resume abc")),
            words("kv --ai -- claude --resume abc")
        );
        assert_eq!(
            kv_ai_command(words(
                "cswap run me@x.io -- --dangerously-skip-permissions --resume abc"
            )),
            words("kv --ai -- cswap me@x.io --dangerously-skip-permissions --resume abc")
        );
        assert_eq!(
            kv_ai_command(words("codex resume abc")),
            words("codex resume abc")
        );
    }

    #[test]
    fn emit_resume_writes_command_and_directory_as_json() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("resume.json");
        let command = vec!["claude".to_string(), "--resume".into(), "abc".into()];
        emit_resume(&path, &command, "/work/app").unwrap();
        let written: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            written,
            serde_json::json!({"command": ["claude", "--resume", "abc"], "directory": "/work/app"})
        );
    }

    #[test]
    fn exec_resume_hands_off_directory_and_command() {
        let mut backend = RecordingExec::default();

        let error = exec_resume_with(
            &mut backend,
            vec![
                "codex".to_string(),
                "resume".to_string(),
                "session-1".to_string(),
            ],
            "/repo/backend".to_string(),
        )
        .unwrap_err();

        assert_eq!(backend.directories, vec!["/repo/backend"]);
        assert_eq!(
            backend.commands,
            vec![vec![
                "codex".to_string(),
                "resume".to_string(),
                "session-1".to_string()
            ]]
        );
        assert!(error.to_string().contains("failed to exec codex"));
    }

    #[test]
    fn exec_resume_skips_empty_directory_and_rejects_empty_command() {
        let mut backend = RecordingExec::default();

        let error =
            exec_resume_with(&mut backend, vec!["code".to_string()], String::new()).unwrap_err();

        assert!(backend.directories.is_empty());
        assert_eq!(backend.commands, vec![vec!["code".to_string()]]);
        assert!(error.to_string().contains("failed to exec code"));

        let mut backend = RecordingExec::default();
        let error = exec_resume_with(&mut backend, Vec::new(), "/repo".to_string()).unwrap_err();
        assert!(backend.directories.is_empty());
        assert!(backend.commands.is_empty());
        assert!(error.to_string().contains("no resume command"));
    }

    #[test]
    fn accepts_legacy_no_version_check_flag() {
        let args = Args::try_parse_from(["fr", "--no-version-check", "--list"]).unwrap();

        assert!(args._no_version_check);
        assert!(args.list_only);
    }

    #[test]
    fn accepts_explicit_tui_theme() {
        let args = Args::try_parse_from(["fr", "--theme", "light"]).unwrap();

        assert_eq!(args.theme, ThemeArg::Light);
    }
}
