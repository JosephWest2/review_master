#![warn(clippy::print_stdout, clippy::print_stderr)]

// println! and eprintln! panic when a stream cannot be written, such as on a
// full disk. By then the command may have saved something, and its exit status
// has to say so, or a script that retries does it twice.
macro_rules! say {
    ($($text:tt)*) => {{
        use std::io::Write as _;
        if let Err(error) = writeln!(std::io::stdout(), $($text)*) {
            crate::lost(error);
        }
    }};
}
macro_rules! note {
    ($($text:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($text)*);
    }};
}

mod app;
mod client;
mod control;
mod daemon;
mod data;
mod install;
mod log;
mod mcp;

use anyhow::{Context, Result, ensure};
use clap::error::{ContextKind, ContextValue};
use clap::{Arg, ArgAction, ArgMatches, Command};
use rvw_server::operations::{Action, OPERATIONS, Operation, RequestJson};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, Read, Write},
    process::ExitCode,
    sync::Once,
};

/// The most a call can send. The daemon refuses more.
const INPUT_LIMIT: usize = 2 << 20;

/// Prints a command's result. Losing it fails a command that only reads. A
/// change was still made, so it succeeds and standard error says what was lost.
fn reply(text: impl std::fmt::Display, changed: bool) -> Result<()> {
    match writeln!(io::stdout(), "{text}") {
        Err(error) if changed => {
            note!("rvw: The command succeeded, but its reply could not be written: {error}");
            Ok(())
        }
        written => written.context("Cannot write the reply"),
    }
}

static LOST: Once = Once::new();

/// Says once that lines of a command's output are missing. Such a command
/// goes on, because what it does matters more than what it prints.
fn lost(error: io::Error) {
    LOST.call_once(|| note!("rvw: The output could not be written: {error}"));
}

// Keep agent credentials out of the detached daemon.
fn daemon_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    rvw_server::desktop_environment(&mut command);
    if let Some(port) = env::var_os("RVW_PORT") {
        command.env("RVW_PORT", port);
    }
    command
}

fn flag(name: &'static str) -> Arg {
    Arg::new(name).long(name).action(ArgAction::SetTrue)
}

/// The schema's own descriptions, so that help and MCP name the same fields.
fn items_help(schema: &Value) -> String {
    let mut help =
        "Items in reading order: a JSON array, file path or - for stdin. Fields of an item:"
            .to_owned();
    for (name, field) in schema["items"]["properties"]
        .as_object()
        .into_iter()
        .flatten()
    {
        if let Some(text) = field["description"].as_str() {
            help += &format!("\n  {name}: {text}");
        }
    }
    help
}

fn operation(
    op: &Operation,
    name: &'static str,
    settings: &rvw_server::settings::Snapshot,
) -> Command {
    let mut cmd = Command::new(name)
        .about(settings.description(op))
        .after_help(settings.instructions())
        .arg(
            Arg::new("input")
                .long("input")
                .short('i')
                .help("JSON object from a file, or - for stdin"),
        )
        .arg(flag("json").help("Print JSON (default)"))
        .arg(flag("schema").help("Print this operation's contract offline"));
    let schema = op.input();
    for field in op.fields() {
        if matches!(op.action, Action::AttachIndex | Action::DetachIndex)
            && matches!(field, "commit" | "file")
        {
            cmd = cmd.arg(Arg::new(field).help(if field == "commit" {
                "Git revision used to build the index, or WORKTREE"
            } else {
                "Path to a prebuilt index.scip"
            }));
            continue;
        }
        if matches!(op.action, Action::InstallIndexer | Action::RemoveIndexer)
            && field == "language"
        {
            cmd = cmd.arg(Arg::new(field).help("Language, such as rust"));
            continue;
        }
        let long = match field {
            "session" if op.action == Action::Wait => "watch-session".into(),
            "session" => "session-label".into(),
            "review_id" => "review".into(),
            "thread_id" => "thread".into(),
            "list_id" => "list".into(),
            "all_repositories" => "all".into(),
            s => s.replace('_', "-"),
        };
        let mut arg = Arg::new(field).long(long);
        // The schema's field description is the one text for MCP and help.
        // An MCP repo must be absolute, while the command resolves relative paths.
        if field != "repo"
            && let Some(help) = schema["properties"][field]["description"].as_str()
        {
            arg = arg.help(help.to_owned());
        }
        if schema["properties"][field]["type"] == "boolean" {
            arg = arg.action(ArgAction::SetTrue);
        }
        if field == "all_repositories" {
            arg = arg
                .help("List review summaries across all repositories")
                .conflicts_with("repo");
        }
        if field == "wait" {
            arg = arg
                .value_name("SECONDS")
                .num_args(0..=1)
                .default_missing_value("true");
        }
        if field == "until" {
            arg = arg.value_name("actionable|push|response|any");
        }
        if field == "state" {
            arg = arg.help("Set the state to addressed, declined, resolved or open (reopen)");
        }
        if field == "release" {
            arg = arg.help("Release your claim and leave the thread open");
        }
        if field == "mode" {
            arg = arg.value_name("blocking|non_blocking");
        }
        if field == "items" {
            arg = arg.help(items_help(&schema["properties"][field]));
        }
        if field == "repo" && op.checks_repo() {
            arg = arg.help("Repository path. With a review or thread, the one it belongs to");
        }
        if op.action == Action::Amend
            && matches!(
                field,
                "head" | "base" | "compare" | "agent" | "session" | "follows" | "options"
            )
        {
            // They come with a submission file, which the description explains.
            arg = arg.hide(true);
        }
        if field == "anchor" {
            arg = arg.help("JSON object with path and optional side, lines and columns, or path and the selection from rvw context");
        }
        cmd = cmd.arg(arg);
    }
    if matches!(
        op.action,
        Action::Wait
            | Action::Status
            | Action::Withdraw
            | Action::EditHeld
            | Action::Decide
            | Action::Gate
            | Action::Revise
            | Action::Amend
            | Action::Reply
    ) {
        cmd = cmd.arg(Arg::new("target"));
    }
    if matches!(
        op.action,
        Action::Find | Action::Change | Action::GetSetting | Action::Unset | Action::Undo
    ) {
        cmd = cmd.arg(
            Arg::new("values")
                .num_args(1..)
                .value_name(match op.action {
                    Action::Change => "KEY=VALUE",
                    Action::Find => "WORDS",
                    Action::Undo => "ID",
                    _ => "KEY",
                }),
        );
    }
    if op.action == Action::Show {
        for name in ["include", "exclude", "contains", "lacks"] {
            cmd = cmd.arg(Arg::new(name).long(name));
        }
        cmd = cmd
            .arg(flag("changed"))
            .arg(flag("no-filters").conflicts_with_all([
                "include", "exclude", "contains", "lacks", "changed", "files",
            ]));
    }
    if op.action == Action::Wait {
        cmd = cmd.arg(flag("response").conflicts_with("until"));
    }
    if client::named(op) {
        cmd = cmd.arg(identity(
            "Your session name, any that you keep using. Needed here, or in RVW_SESSION",
        ));
    }
    cmd
}

fn identity(help: &'static str) -> Arg {
    Arg::new("identity").long("session").help(help)
}

// A global clap option keeps only the last value across subcommands.
// Keep each occurrence until the caller identity has been checked.
fn with_session(command: Command) -> Command {
    let own = command
        .get_arguments()
        .any(|arg| arg.get_id() == "identity");
    let general = (!own).then(|| identity("Caller name, defaults to RVW_SESSION"));
    command.args(general).mut_subcommands(with_session)
}

fn cli() -> Command {
    let settings = data::settings();
    let mut app = Command::new("rvw")
        .version(env!("CARGO_PKG_VERSION"))
        .about("Review Master")
        .after_help(settings.instructions())
        .subcommand(
            Command::new("serve")
                .about("Run the local daemon in the foreground")
                .arg(flag("detached").hide(true)),
        )
        .subcommand(
            Command::new("sessions")
                .about("List paired browser sessions")
                .arg(flag("history").help("Include ended sessions and delivered response ids"))
                .subcommand(
                    Command::new("revoke")
                        .about("Revoke a browser session by id or all sessions")
                        .arg(Arg::new("id").required(true)),
                ),
        )
        .subcommand(Command::new("desktop").hide(true))
        .arg(
            Arg::new("path")
                .value_name("PATH[:LINE]")
                .help("Explore a file or directory, for example rvw ."),
        )
        .arg(
            Arg::new("at")
                .long("at")
                .requires("path")
                .help("Commit to open (defaults to WORKTREE)"),
        )
        .arg(
            Arg::new("compare")
                .long("compare")
                .requires("path")
                .help("Compare directly with this commit"),
        )
        .arg(
            flag("browser")
                .requires("path")
                .help("Open the path in a browser instead of the app"),
        )
        .subcommand(Command::new("stop").about("Stop the local daemon"))
        .subcommand(Command::new("mcp").about("Serve review tools over stdio"))
        .subcommand(
            Command::new("uninstall")
                .about("Remove the installed MCP entries")
                .arg(flag("dry-run")),
        )
        .subcommand(
            Command::new("install")
                .about("Add the MCP server to detected clients")
                .arg(flag("dry-run")),
        )
        .subcommand(
            Command::new("open")
                .about("Open the queue or a review in the desktop app")
                .arg(flag("browser").help("Pair and open a browser instead"))
                .arg(flag("without-stylesheet").help("Leave out your own CSS in this window"))
                .arg(Arg::new("review")),
        );
    let mut list = Command::new("reading-list")
        .subcommand_required(true)
        // In the overview it stands for the whole group.
        .about(
            OPERATIONS
                .iter()
                .find(|op| op.action == Action::SetList)
                .map(|op| settings.description(op))
                .unwrap_or_default(),
        );
    let mut index = Command::new("index")
        .subcommand_required(true)
        .about("Build, attach or remove precise navigation indexes")
        .after_help(settings.instructions());
    let mut config = Command::new("config")
        .subcommand_required(true)
        .about("Find and change settings");
    let mut guidance = Command::new("guidance").subcommand_required(true);
    let mut thread = Command::new("thread")
        .subcommand_required(true)
        .about("Start a discussion");
    for op in OPERATIONS {
        if let Some(name) = op.command.strip_prefix("index ") {
            index = index.subcommand(operation(op, name, &settings));
        } else if let Some(name) = op.command.strip_prefix("reading-list ") {
            list = list.subcommand(operation(op, name, &settings));
        } else if let Some(name) = op.command.strip_prefix("config ") {
            config = config.subcommand(operation(op, name, &settings));
        } else if let Some(name) = op.command.strip_prefix("guidance ") {
            guidance = guidance.subcommand(operation(op, name, &settings));
        } else if let Some(name) = op.command.strip_prefix("thread ") {
            thread = thread.subcommand(operation(op, name, &settings));
        } else {
            app = app.subcommand(operation(op, op.command, &settings));
        }
    }
    with_session(
        app.subcommand(list)
            .subcommand(index)
            .subcommand(config)
            .subcommand(guidance)
            .subcommand(thread),
    )
}

fn read(path: &str) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    let reader: Box<dyn Read> = if path == "-" {
        Box::new(io::stdin())
    } else {
        Box::new(fs::File::open(path)?)
    };
    reader.take(INPUT_LIMIT as u64 + 1).read_to_end(&mut data)?;
    ensure!(data.len() <= INPUT_LIMIT, "Input exceeds 2 MiB");
    Ok(data)
}

fn arguments(op: &Operation, m: &ArgMatches) -> Result<Value> {
    let mut args = if let Some(path) = m.get_one::<String>("input") {
        let data = read(path).map_err(|error| {
            if path.trim_start().starts_with(['{', '[']) {
                anyhow::anyhow!(
                    "--input takes a file name, or - to read standard input, not the JSON itself"
                )
            } else {
                error.context(format!("Cannot read --input {path}"))
            }
        })?;
        RequestJson::unique(&data)?
    } else {
        json!({})
    };
    let fields = args
        .as_object_mut()
        .context("Expected an object of arguments")?;
    if op.action == Action::Decide {
        // Check all three sources before a flag or positional id replaces the JSON target.
        let positional = m.get_one::<String>("target");
        let named = m.get_one::<String>("review_id");
        if let Some(id) = positional.or(named) {
            ensure!(
                named.is_none_or(|s| s == id)
                    && fields
                        .get("review_id")
                        .is_none_or(|value| value == id.as_str()),
                "Conflicting review ids for decide"
            );
        }
    }
    let mut set = |name: &str, value: Value| -> Result<()> {
        if matches!(
            op.action,
            Action::Gate | Action::Reply | Action::StartThread | Action::Status
        ) || matches!(op.action, Action::AttachIndex | Action::DetachIndex)
            || (op.action == Action::List && matches!(name, "repo" | "all_repositories"))
            || op.action == Action::Amend
            || (name == "repo" && op.checks_repo())
        {
            // Two spellings of one path agree.
            let path = |value: &Value| fs::canonicalize(value.as_str()?).ok();
            ensure!(
                fields.get(name).is_none_or(|prior| prior == &value
                    || name == "repo" && path(prior).is_some() && path(prior) == path(&value)),
                "Conflicting {name} values for {}{}",
                op.command,
                if op.action == Action::Gate && name == "commit" {
                    ". Its argument is the commit, and --review names the review"
                } else {
                    ""
                }
            );
        }
        fields.insert(name.into(), value);
        Ok(())
    };
    for name in op.fields() {
        if m.value_source(name) != Some(clap::parser::ValueSource::CommandLine) {
            continue;
        }
        let value = if matches!(
            name,
            "all_repositories"
                | "open_threads"
                | "claim"
                | "release"
                | "modified"
                | "quiet"
                | "clear"
                | "discard"
                | "close"
        ) {
            json!(true)
        } else {
            let s = m.get_one::<String>(name).unwrap();
            match name {
                "anchor" | "revision" if op.action == Action::StartThread => {
                    RequestJson::unique(s.as_bytes())?
                }
                "locations" | "notes" if op.viewer() && !s.trim_start().starts_with('[') => {
                    RequestJson::unique(&read(s)?)?
                }
                "locations" | "notes" | "files" if op.viewer() => RequestJson::unique(s.as_bytes())?,
                "items" if !s.trim_start().starts_with('[') => RequestJson::unique(&read(s)?)?,
                "base" | "cursor" if s == "null" => Value::Null,
                "revision"
                    if matches!(op.action, Action::Decide | Action::Gate | Action::Amend) =>
                {
                    let revision: u32 = serde_json::from_str(s)?;
                    ensure!(revision > 0, "Expected a positive revision");
                    json!(revision)
                }
                "environment" => RequestJson::unique(s.as_bytes()).context(
                    r#"Expected an object of texts after --environment, such as {"PATH":"/usr/bin"}"#,
                )?,
                "revision" if op.action == Action::Status => RequestJson::unique(s.as_bytes())?,
                "wait" => serde_json::from_str(s)
                    .ok()
                    .filter(|v: &Value| v == true || v.is_u64())
                    .context("Expected whole seconds after --wait")?,
                "id" | "keys" | "changes" | "revision" | "items" => {
                    RequestJson::unique(s.as_bytes())?
                }
                "options" | "addresses" | "reviews" if s.trim_start().starts_with('[') => {
                    RequestJson::unique(s.as_bytes())?
                }
                "reviews" | "addresses" => json!(s.split(',').collect::<Vec<_>>()),
                _ => json!(s),
            }
        };
        set(name, value)?;
    }
    if let Ok(Some(values)) = m.try_get_many::<String>("values") {
        let values = values.collect::<Vec<_>>();
        let (field, value) = match op.action {
            Action::Find => (
                "query",
                json!(values.into_iter().cloned().collect::<Vec<_>>().join(" ")),
            ),
            Action::Change => {
                let mut changes = vec![];
                for pair in values {
                    let (key, raw) = pair.split_once('=').context("Expected key=value")?;
                    let value = if raw == "-" {
                        let mut text = String::new();
                        io::stdin()
                            .take(INPUT_LIMIT as u64 + 1)
                            .read_to_string(&mut text)?;
                        ensure!(text.len() <= INPUT_LIMIT, "Input exceeds 2 MiB");
                        json!(text.trim_end_matches(['\r', '\n']))
                    } else {
                        serde_json::from_str(raw).unwrap_or_else(|_| json!(raw))
                    };
                    changes.push(json!({"key":key,"value":value}));
                }
                ("changes", json!(changes))
            }
            _ => {
                ensure!(values.len() == 1, "Expected one argument");
                if op.action == Action::Undo {
                    ("id", json!(values[0].parse::<i64>()?))
                } else {
                    ("setting", json!(values[0]))
                }
            }
        };
        set(field, value)?;
    }
    if let Ok(Some(target)) = m.try_get_one::<String>("target") {
        let (name, value) = match op.action {
            Action::Wait => ("reviews", json!([target])),
            Action::Reply => ("thread_id", json!(target)),
            Action::Gate => ("commit", json!(target)),
            _ => ("review_id", json!(target)),
        };
        set(name, value)?;
    }
    if op.action == Action::Gate {
        ensure!(
            ["review_id", "revision", "option"]
                .iter()
                .all(|name| fields.contains_key(*name)),
            "The gate needs an exact answer. Use rvw gate <commit> --review <id> --revision <number> --option <id>"
        );
    }
    if op.action == Action::Wait && m.get_flag("response") {
        fields.insert("until".into(), json!("response"));
    }
    if op.action == Action::Show {
        if m.get_flag("no-filters") {
            fields.insert("files".into(), Value::Null);
        } else {
            for name in ["include", "exclude", "contains", "lacks", "changed"] {
                if m.value_source(name) == Some(clap::parser::ValueSource::CommandLine) {
                    let filters = fields
                        .entry("files")
                        .or_insert(json!({}))
                        .as_object_mut()
                        .context("Expected files to be an object")?;
                    filters.insert(
                        name.into(),
                        if name == "changed" {
                            json!(true)
                        } else {
                            json!(m.get_one::<String>(name))
                        },
                    );
                }
            }
        }
    }
    if op.required.contains(&"repo")
        || (op.action == Action::List && !fields.get("all_repositories").is_some_and(|v| v == true))
        || (op.viewer() && !fields.contains_key("review_id"))
    {
        fields.entry("repo").or_insert(json!("."));
    }
    if let Some(repo) = fields.get_mut("repo")
        && let Some(path) = repo.as_str()
    {
        ensure!(!path.is_empty(), "Give a repository path");
        *repo = json!(env::current_dir()?.join(path));
    }
    if op.action == Action::AttachIndex
        && let Some(path) = fields.get_mut("file")
        && let Some(file) = path.as_str()
    {
        *path = json!(env::current_dir()?.join(file));
    }
    Ok(args)
}

async fn run() -> Result<ExitCode> {
    if env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--keyring-helper")) {
        return Ok(if rvw_server::settings::keyring_helper() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        });
    }
    if env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new(rvw_server::COLOUR_HELPER)) {
        let limit = env::args().nth(2).and_then(|limit| limit.parse().ok());
        return Ok(if limit.is_some_and(rvw_server::colour_helper) {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        });
    }
    let matches = cli().try_get_matches().unwrap_or_else(|mut e| {
        if let Some(ContextValue::String(text)) = e.get(ContextKind::InvalidArg)
            && !text.starts_with('-')
            && text.ends_with(".json")
            && takes_input()
        {
            let tip = "to read the request from a file, use '--input <file>'";
            e.insert(
                ContextKind::Suggested,
                ContextValue::StyledStrs(vec![tip.into()]),
            );
        }
        if e.get(ContextKind::InvalidArg) == Some(&ContextValue::String("--tour".into())) {
            let tip = rvw_server::operations::TOUR;
            e.insert(
                ContextKind::Suggested,
                ContextValue::StyledStrs(vec![tip.into()]),
            );
        }
        // It repeats an argument that nothing expects, such as a pasted token.
        if let Some(ContextValue::String(text)) = e.get(ContextKind::InvalidArg)
            && text.chars().count() > 40
        {
            let start = text.chars().take(20).collect::<String>() + "…";
            e.insert(ContextKind::InvalidArg, ContextValue::String(start));
        }
        e.exit()
    });
    let mut explicit =
        std::iter::successors(Some(&matches), |m| m.subcommand().map(|(_, sub)| sub))
            .filter_map(|m| m.get_one::<String>("identity"));
    let name = explicit.next();
    ensure!(
        explicit.next().is_none(),
        "Give --session once, before or after the command"
    );
    let session = name.cloned().or_else(|| {
        env::var("RVW_SESSION")
            .ok()
            .filter(|s| !s.trim().is_empty())
    });
    if let Some(raw) = matches.get_one::<String>("path") {
        let (path, line) = match raw.rsplit_once(':') {
            Some((path, digits))
                if !digits.is_empty()
                    && digits.bytes().all(|c| c.is_ascii_digit())
                    && !std::path::Path::new(raw).exists() =>
            {
                let n = digits.parse::<u32>()?;
                ensure!(n > 0, "Use one-based line numbers");
                (path, Some(n))
            }
            _ => (raw.as_str(), None),
        };
        ensure!(!path.is_empty(), "Choose a directory or file");
        let path = env::current_dir()?.join(path);
        let mut input = json!({
            "path":path.to_str().context("Expected a UTF-8 path")?, "line":line,
            "at":matches.get_one::<String>("at")
        });
        // Without it the person's setting says what to compare with.
        if let Some(compare) = matches.get_one::<String>("compare") {
            input["compare"] = json!(compare);
        }
        let opened = |value: &Value| {
            let error = value["error"]["message"].as_str();
            let error = error.unwrap_or("Cannot open this path").to_owned();
            let id = value["exploration_id"].as_str().context(error);
            id.map(str::to_owned)
        };
        let mut value = client::request("explore", input, None, Some("1")).await?;
        let id = opened(&value)?;
        // Agents have overlooked the person's instructions above other text, so
        // they end the output. The browser starts after that, because its opener
        // can fail or wait for the browser to close.
        let page = install::page(&format!("explore={id}"), matches.get_flag("browser")).await;
        let mut browser = None;
        if value["partial"] == true {
            // The page has the first file. Whether all can be read is known later, and the
            // browser does not wait for that.
            if let Ok(install::Page::Pair(path)) = &page {
                let path = path.clone();
                browser = Some(tokio::task::spawn_blocking(move || install::browse(&path)));
            }
            let all = json!({"from":{"exploration_id":id},"refresh":true,"report":true});
            value = client::request("explore", all, None, Some("1")).await?;
            opened(&value)?;
        }
        match &page {
            Ok(install::Page::Pair(path)) => say!(
                "Opening the browser. Pairing it is the person's step, and nothing waits for it. If no browser opens, {} does the same within 60 seconds.",
                path.display()
            ),
            Ok(install::Page::Window(shown)) => say!("{}", install::in_window(*shown)),
            Err(_) => {}
        }
        if let Some(notice) = value["notice"].as_str() {
            say!("{notice}");
        }
        for entry in value["navigation"].as_array().into_iter().flatten() {
            let language = entry["language"].as_str().unwrap_or_default();
            // These can quote a file name. On one line, that cannot pass for
            // text of ours or the person's.
            let one_line = |text: &str| {
                text.replace(
                    |c: char| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'),
                    " ",
                )
            };
            let [project, state, guidance] =
                ["project", "state", "guidance"].map(|key| entry[key].as_str().map(one_line));
            let place = match project.as_deref() {
                None | Some(".") => String::new(),
                Some(project) => format!(" in {project}"),
            };
            // An entry before it says what to do about the same state.
            let text = guidance.or(state.map(|s| s.replace('_', " ")));
            say!("{language} navigation{place}: {}", text.unwrap_or_default());
            if let Some(tree) = entry["tree"].as_str() {
                say!("Tree {tree}");
            }
            if let Some(settings) = entry["settings"].as_object() {
                say!("Built with {}", json!(settings));
            }
            for warning in entry["warnings"].as_array().into_iter().flatten() {
                say!("{}", one_line(warning.as_str().unwrap_or_default()));
            }
        }
        if let Some(text) = value["standing_instructions"].as_str() {
            say!("\n{text}");
        }
        match (page?, browser) {
            (_, Some(browser)) => browser.await??,
            (install::Page::Pair(path), None) => install::browse(&path)?,
            _ => {}
        }
        return Ok(ExitCode::SUCCESS);
    }
    match matches.subcommand() {
        None => {
            daemon::ensure_running().await?;
            cli().print_help()?;
        }
        Some(("sessions", m)) => {
            let command = if let Some(("revoke", args)) = m.subcommand() {
                let id = args.get_one::<String>("id").unwrap();
                ensure!(
                    id == "all" || id.parse::<i64>().is_ok_and(|i| i > 0),
                    "Give a browser session id or all"
                );
                format!("revoke {id}")
            } else if m.get_flag("history") {
                "history".into()
            } else {
                "sessions".into()
            };
            daemon::ensure_running().await?;
            // Agents have asked for the sessions and stopped there. This does
            // not go into the JSON.
            if command == "sessions"
                && let Some(text) = data::settings().standing_instructions()
            {
                note!("{text}");
            }
            let text = control::endpoint(&data::directory()?, &command).await?;
            reply(text, command.starts_with("revoke"))?;
        }
        Some(("stop", _)) => daemon::stop().await?,
        Some(("serve", m)) => daemon::serve(m.get_flag("detached")).await?,
        Some(("mcp", _)) => mcp::serve(session).await?,
        Some((name @ ("install" | "uninstall"), m)) => {
            install::install(m.get_flag("dry-run"), name == "uninstall").await?
        }
        Some(("desktop", _)) => {
            // Chromium leaves its crash pipe and other descriptors inheritable
            // on Linux. A detached daemon must not keep the launcher alive.
            #[cfg(target_os = "linux")]
            for entry in fs::read_dir("/proc/self/fd")? {
                if let Ok(n @ 3..) = entry?.file_name().to_string_lossy().parse::<i32>() {
                    // SAFETY: this single-threaded launcher hasn't started any
                    // tasks yet and keeps the directory open during iteration.
                    let fd = unsafe { std::os::fd::BorrowedFd::borrow_raw(n) };
                    rustix::io::fcntl_setfd(fd, rustix::io::FdFlags::CLOEXEC)?;
                }
            }
            daemon::ensure_running().await?;
            reply(json!(data::directory()?), false)?;
        }
        Some(("open", m)) => {
            let review = m
                .get_one::<String>("review")
                .map(String::as_str)
                .unwrap_or_default();
            ensure!(
                review.is_empty()
                    || review
                        .strip_prefix("rv_")
                        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit())),
                "Expected a review id such as rv_1"
            );
            let mut target = review.to_owned();
            if m.get_flag("without-stylesheet") {
                target += rvw_server::WITHOUT_STYLESHEET;
            }
            install::open(&target, m.get_flag("browser")).await?;
        }
        Some((name, m)) => {
            let (name, m) = if matches!(
                name,
                "reading-list" | "config" | "guidance" | "thread" | "index"
            ) {
                let (sub, m) = m.subcommand().unwrap();
                (format!("{name} {sub}"), m)
            } else {
                (name.into(), m)
            };
            let op = OPERATIONS.iter().find(|o| o.command == name).unwrap();
            if m.get_flag("schema") {
                reply(data::settings().tool(op), false)?;
                return Ok(ExitCode::SUCCESS);
            }
            let args = arguments(op, m)?;
            let value = if op.settings() && session.is_none() && args.get("caller").is_none() {
                client::command_line(op, args).await?
            } else {
                client::call(op, args, session.as_deref(), client::Interface::Cli).await?
            };
            let failed = value.get("error").is_some();
            reply(&value, op.changes() && !failed)?;
            if failed {
                return Ok(ExitCode::from(2));
            }
            // Agents overlook it inside the JSON, and read the end.
            if matches!(op.action, Action::Submit | Action::Amend | Action::Revise)
                && let Some(next) = value["next"].as_str()
            {
                note!("{next}");
            }
            if value["allowed"] == false {
                return Ok(ExitCode::FAILURE);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Whether the command that was typed reads its request from a file.
fn takes_input() -> bool {
    let mut command = cli();
    for name in env::args_os().skip(1) {
        if let Some(inner) = command.find_subcommand(&name) {
            command = inner.clone();
        }
    }
    command.get_arguments().any(|arg| arg.get_id() == "input")
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match run().await {
        Ok(code) => code,
        Err(error) => {
            note!("rvw: {error:#}");
            ExitCode::from(2)
        }
    }
}
