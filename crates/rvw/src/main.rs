mod client;
mod control;
mod daemon;
mod data;
mod install;
mod log;
mod mcp;

use anyhow::{Context, Result, ensure};
use clap::{Arg, ArgAction, ArgMatches, Command};
use rvw_server::operations::{Action, GUIDANCE, OPERATIONS, Operation};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{self, Read},
    process::ExitCode,
};

// Do not copy an agent client's credentials to the daemon or desktop opener.
fn child_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    command.env_clear();
    for key in [
        "HOME",
        "PATH",
        "RVW_PORT",
        "LANG",
        "LC_ALL",
        "TMPDIR",
        "USER",
        "LOGNAME",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "DBUS_SESSION_BUS_ADDRESS",
        "XDG_RUNTIME_DIR",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_TYPE",
        "XDG_DATA_DIRS",
        "XDG_CONFIG_DIRS",
        "KDE_FULL_SESSION",
    ] {
        if let Some(value) = env::var_os(key) {
            command.env(key, value);
        }
    }
    command
}

fn flag(name: &'static str) -> Arg {
    Arg::new(name).long(name).action(ArgAction::SetTrue)
}

fn operation(op: &Operation, name: &'static str) -> Command {
    let mut cmd = Command::new(name)
        .about(op.description)
        .after_help(GUIDANCE)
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
        let long = match field {
            "session" if op.action == Action::Wait => "watch-session".into(),
            "session" => "session-label".into(),
            "review_id" => "review".into(),
            "thread_id" => "thread".into(),
            s => s.replace('_', "-"),
        };
        let mut arg = Arg::new(field).long(long);
        if schema["properties"][field]["type"] == "boolean" {
            arg = arg.action(ArgAction::SetTrue);
        }
        if field == "base" {
            arg = arg.help("Base commit, or null to remove the comparison");
        }
        if field == "items" {
            arg = arg.help("Array as JSON, file path or - for stdin");
        }
        cmd = cmd.arg(arg);
    }
    if matches!(
        op.action,
        Action::Wait
            | Action::Status
            | Action::Withdraw
            | Action::Gate
            | Action::Revise
            | Action::Amend
            | Action::Reply
    ) {
        cmd = cmd.arg(Arg::new("target"));
    }
    if op.action == Action::Wait {
        cmd = cmd.arg(flag("response"));
    }
    cmd
}

fn cli() -> Command {
    let mut app = Command::new("rvw")
        .version(env!("CARGO_PKG_VERSION"))
        .about("Review Master")
        .after_help(GUIDANCE)
        .arg(
            Arg::new("identity")
                .long("session")
                .global(true)
                .help("Caller name, defaults to RVW_SESSION"),
        )
        .subcommand(
            Command::new("serve")
                .about("Run the local daemon in the foreground")
                .arg(flag("detached").hide(true)),
        )
        .subcommand(
            Command::new("sessions")
                .about("List paired browser sessions")
                .subcommand(
                    Command::new("revoke")
                        .about("Revoke a browser session by id or all sessions")
                        .arg(Arg::new("id").required(true)),
                ),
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
                .about("Add the MCP server to detected clients and pair the browser")
                .arg(flag("dry-run")),
        )
        .subcommand(
            Command::new("open")
                .about("Pair the browser and open the queue or a review")
                .arg(Arg::new("review")),
        );
    let mut list = Command::new("reading-list")
        .subcommand_required(true)
        .about("Manage the repository reading list");
    for op in OPERATIONS {
        if let Some(name) = op.command.strip_prefix("reading-list ") {
            list = list.subcommand(operation(op, name));
        } else {
            app = app.subcommand(operation(op, op.command));
        }
    }
    app.subcommand(list)
}

fn read(path: &str) -> Result<Value> {
    let mut data = Vec::new();
    let reader: Box<dyn Read> = if path == "-" {
        Box::new(io::stdin())
    } else {
        Box::new(fs::File::open(path)?)
    };
    reader.take((2 << 20) + 1).read_to_end(&mut data)?;
    ensure!(data.len() <= 2 << 20, "Input exceeds 2 MiB");
    Ok(serde_json::from_slice(&data)?)
}

fn arguments(op: &Operation, m: &ArgMatches) -> Result<Value> {
    let mut args = m
        .get_one::<String>("input")
        .map(|s| read(s))
        .transpose()?
        .unwrap_or(json!({}));
    let fields = args
        .as_object_mut()
        .context("Expected an object of arguments")?;
    for name in op.fields() {
        if m.value_source(name) != Some(clap::parser::ValueSource::CommandLine) {
            continue;
        }
        let value = if matches!(name, "open_threads" | "claim") {
            json!(true)
        } else {
            let s = m.get_one::<String>(name).unwrap();
            match name {
                "items" if !s.trim_start().starts_with('[') => read(s)?,
                "base" if s == "null" => Value::Null,
                "revision" | "items" => serde_json::from_str(s)?,
                "options" | "addresses" | "reviews" if s.trim_start().starts_with('[') => {
                    serde_json::from_str(s)?
                }
                "reviews" | "addresses" => json!(s.split(',').collect::<Vec<_>>()),
                _ => json!(s),
            }
        };
        fields.insert(name.into(), value);
    }
    if let Ok(Some(target)) = m.try_get_one::<String>("target") {
        let (name, value) = match op.action {
            Action::Wait => ("reviews", json!([target])),
            Action::Reply => ("thread_id", json!(target)),
            Action::Gate => ("commit", json!(target)),
            _ => ("review_id", json!(target)),
        };
        fields.insert(name.into(), value);
    }
    if op.action == Action::Wait && m.get_flag("response") {
        fields.insert("until".into(), json!("response"));
    }
    if op.required.contains(&"repo") {
        fields.entry("repo").or_insert(json!("."));
    }
    if let Some(repo) = fields.get_mut("repo")
        && let Some(path) = repo.as_str()
    {
        ensure!(!path.is_empty(), "Give a repository path");
        *repo = json!(env::current_dir()?.join(path));
    }
    Ok(args)
}

async fn run() -> Result<ExitCode> {
    let matches = cli().get_matches();
    let session = matches.get_one::<String>("identity").cloned().or_else(|| {
        env::var("RVW_SESSION")
            .ok()
            .filter(|s| !s.trim().is_empty())
    });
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
            } else {
                "sessions".into()
            };
            daemon::ensure_running().await?;
            println!(
                "{}",
                control::endpoint(&data::directory()?, Some(&command))
                    .await?
                    .1
                    .unwrap()
            );
        }
        Some(("stop", _)) => daemon::stop().await?,
        Some(("serve", m)) => daemon::serve(m.get_flag("detached")).await?,
        Some(("mcp", _)) => mcp::serve(session).await?,
        Some((name @ ("install" | "uninstall"), m)) => {
            install::install(m.get_flag("dry-run"), name == "uninstall").await?
        }
        Some(("open", m)) => install::open(m.get_one::<String>("review")).await?,
        Some((name, m)) => {
            let (name, m) = if name == "reading-list" {
                let (sub, m) = m.subcommand().unwrap();
                (format!("{name} {sub}"), m)
            } else {
                (name.into(), m)
            };
            let op = OPERATIONS.iter().find(|o| o.command == name).unwrap();
            if m.get_flag("schema") {
                println!("{}", op.tool());
                return Ok(ExitCode::SUCCESS);
            }
            let value = client::call(op, arguments(op, m)?, session.as_deref()).await?;
            println!("{value}");
            if value.get("error").is_some() {
                return Ok(ExitCode::from(2));
            }
            if value["allowed"] == false {
                return Ok(ExitCode::FAILURE);
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match run().await {
        Ok(code) => code,
        Err(error) => {
            eprintln!("rvw: {error:#}");
            ExitCode::from(2)
        }
    }
}
