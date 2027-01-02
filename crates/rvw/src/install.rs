//! Plan byte-range edits to user settings. The receipt records only our
//! generated entry and which containers we created, never unrelated settings.
use crate::{app, control, daemon, data};
use anyhow::{Context, Result, ensure};
use rvw_server::Shown;
use serde_json::{Value, json, value::RawValue};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Write},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const NAME: &str = "review_master";
type Object<'a> = BTreeMap<String, &'a RawValue>;

struct Edit<'a> {
    server: &'a Value,
    receipt: &'a mut Value,
    remove: bool,
}

impl Edit<'_> {
    // Keep custom commands and client-specific options intact. A prior
    // registration may have moved, including one from the original installer.
    fn managed(&self, entry: &Value) -> bool {
        let Some(command) = entry["command"].as_str() else {
            return false;
        };
        let mut prior = self.receipt["server"].clone();
        if prior.is_object() {
            if prior["command"] != command {
                if self.remove || !Path::new(command).is_absolute() || Path::new(command).is_file()
                {
                    return false;
                }
                prior["command"] = json!(command);
            }
            return prior == *entry;
        }
        !self.remove
            && Path::new(command).is_absolute()
            && Path::new(command).file_name().is_some_and(|n| n == "rvw")
            && !Path::new(command).is_file()
            && *entry == json!({"command":command,"args":["mcp"]})
    }

    fn codex(&mut self, text: &str) -> Result<Option<String>> {
        let doc = toml_edit::Document::parse(text)
            .map_err(|_| anyhow::anyhow!("Cannot safely edit this TOML file"))?;
        let servers = doc.get("mcp_servers");
        let inline = servers.and_then(|s| s.as_inline_table());
        let mut next = text.to_owned();
        if let Some(entry) = servers.and_then(|t| t.get(NAME)) {
            let Some(table) = entry.as_table_like() else {
                return Ok(None);
            };
            let Some(cmd) = entry.get("command").and_then(|c| c.as_str()) else {
                return Ok(None);
            };
            let Some(args) = entry.get("args").and_then(|a| a.as_array()) else {
                return Ok(None);
            };
            if args.len() != 1 || args.get(0).and_then(|s| s.as_str()) != Some("mcp") {
                return Ok(None);
            }
            let mut old = json!({"command":cmd,"args":["mcp"]});
            if let Some(vars) = entry.get("env").and_then(|v| v.as_table_like()) {
                old["env"] = json!(
                    vars.iter()
                        .map(|(k, v)| (k, v.as_str()))
                        .collect::<BTreeMap<_, _>>()
                );
            }
            if let Some(names) = entry.get("env_vars").and_then(|v| v.as_array()) {
                old["env_vars"] = names.iter().map(|name| name.as_str()).collect();
            }
            if table.len() != old.as_object().unwrap().len()
                || !self.managed(&old)
                || (!self.remove && old == *self.server)
            {
                return Ok(None);
            }
            let passed = &self.server["env_vars"];
            if !self.remove
                && old["env"] == self.server["env"]
                && (old["env_vars"].is_null() || old["env_vars"] == *passed)
            {
                let span = entry["command"].span().context("Missing command span")?;
                let command = toml_edit::Value::from(self.server["command"].as_str().unwrap());
                let mut edits = vec![(span, command.to_string())];
                // An entry from before this had a list keeps its comments and its place.
                if old["env_vars"].is_null() && !passed.is_null() {
                    let end = entry["args"].span().context("Missing args span")?.end;
                    let between = if inline.is_some() { ", " } else { "\n" };
                    edits.push((end..end, format!("{between}env_vars = {passed}")));
                }
                edits.sort_by_key(|(span, _)| std::cmp::Reverse(span.start));
                for (span, text) in edits {
                    next.replace_range(span, &text);
                }
                return Ok(Some(next));
            }
            let span = entry.span().context("Missing server span")?;
            if let Some(inline) = inline {
                let start = inline
                    .key(NAME)
                    .and_then(|k| k.span())
                    .context("Missing inline key")?
                    .start;
                remove_member(&mut next, start, span.end);
            } else {
                ensure!(
                    text[span.clone()].starts_with("[mcp_servers.review_master]"),
                    "Cannot safely remove a customised server table"
                );
                // A table span covers only its header. Stop at the last
                // owned value, leaving any following comment or table alone.
                let end = table
                    .iter()
                    .filter_map(|(_, v)| v.span())
                    .map(|s| s.end)
                    .max()
                    .context("Missing server fields")?;
                ensure!(
                    !text[span.end..end]
                        .lines()
                        .any(|line| line.trim_start().starts_with('#')),
                    "Cannot safely remove a commented server table"
                );
                let start = span.start
                    - usize::from(
                        text[..span.start].ends_with('\n') && text[end..].starts_with('\n'),
                    );
                let end = end + usize::from(text[end..].starts_with('\n'));
                next.replace_range(start..end, "");
            }
            if !self.remove {
                return self.codex(&next);
            }
        } else {
            if self.remove {
                return Ok(None);
            }
            let command = toml_edit::Value::from(self.server["command"].as_str().unwrap());
            let vars = self.server["env"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| format!("{k} = {}", toml_edit::Value::from(v.as_str().unwrap())))
                .collect::<Vec<_>>()
                .join(", ");
            let mut fields = vec![
                format!("command = {command}"),
                r#"args = ["mcp"]"#.to_owned(),
                format!("env = {{ {vars} }}"),
            ];
            if let Some(names) = self.server.get("env_vars") {
                fields.push(format!("env_vars = {names}"));
            }
            if let Some(table) = inline {
                let at = table.span().context("Missing inline table span")?.start + 1;
                let comma = if table.is_empty() { "" } else { "," };
                next.insert_str(at, &format!("{NAME} = {{ {} }}{comma}", fields.join(", ")));
            } else {
                next.push_str(&format!("\n[mcp_servers.{NAME}]\n{}\n", fields.join("\n")));
            }
        }
        toml_edit::Document::parse(next.as_str())
            .map_err(|_| anyhow::anyhow!("Cannot safely edit this TOML file"))?;
        Ok(Some(next))
    }

    fn json(&mut self, text: &str) -> Result<Option<String>> {
        let (bom, body) = if let Some(b) = text.strip_prefix('\u{feff}') {
            ("\u{feff}", b)
        } else {
            ("", text)
        };
        let body = if body.is_empty() { "{}" } else { body };
        let object = |s| {
            serde_json::from_str::<Object>(s).map_err(|_| {
                anyhow::anyhow!(
                    "Expected a JSON object. Files with comments cannot be edited safely"
                )
            })
        };
        let root = object(body)?;
        let mut next = body.to_owned();
        let offset = |s: &str| s.as_ptr() as usize - body.as_ptr() as usize;
        if let Some(raw) = root.get("mcpServers") {
            let servers = object(raw.get())?;
            if let Some(entry) = servers.get(NAME) {
                let old: Value = serde_json::from_str(entry.get())?;
                if !self.managed(&old) || (!self.remove && old == *self.server) {
                    return Ok(None);
                }
                let start = offset(entry.get());
                if !self.remove {
                    next.replace_range(start..start + entry.get().len(), &self.server.to_string());
                } else {
                    let (name, value) = if servers.len() == 1 && self.receipt["container"] == true {
                        ("mcpServers", raw.get())
                    } else {
                        (NAME, entry.get())
                    };
                    let pos = offset(value);
                    let key = body[..pos]
                        .trim_end()
                        .strip_suffix(':')
                        .context("Expected a JSON key")?
                        .trim_end();
                    let start = key
                        .strip_suffix(&format!("\"{name}\""))
                        .context("Cannot remove an escaped server key safely")?
                        .len();
                    remove_member(&mut next, start, pos + value.len());
                }
            } else {
                if self.remove {
                    return Ok(None);
                }
                let comma = if servers.is_empty() { "" } else { "," };
                next.insert_str(
                    offset(raw.get()) + 1,
                    &format!("\"{NAME}\":{}{comma}", self.server),
                );
                self.receipt["container"] = json!(false);
            }
        } else {
            if self.remove {
                return Ok(None);
            }
            let comma = if root.is_empty() { "" } else { "," };
            next.insert_str(
                offset(body.trim_start()) + 1,
                &format!("\"mcpServers\":{{\"{NAME}\":{}}}{comma}", self.server),
            );
            self.receipt["container"] = json!(true);
        }
        object(&next)?;
        if self.remove && self.receipt["empty"] == true && next == "{}" {
            next.clear();
        }
        Ok(Some(format!("{bom}{next}")))
    }
}

fn remove_member(text: &mut String, start: usize, end: usize) {
    let after = text[end..].trim_start();
    let before = text[..start].trim_end();
    if after.starts_with(',') {
        text.replace_range(start..text.len() - after.len() + 1, "");
    } else if before.ends_with(',') {
        text.replace_range(before.len() - 1..end, "");
    } else {
        text.replace_range(start..end, "");
    }
}

struct Change {
    path: PathBuf,
    before: Option<String>,
    after: Option<String>,
    mode: u32,
}

fn read(path: &Path) -> Result<(Option<String>, u32)> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok((None, 0o600)),
        Err(e) => Err(e.into()),
        Ok(m) => {
            ensure!(
                m.is_file() && m.nlink() == 1 && m.uid() == rustix::process::geteuid().as_raw(),
                "Expected a user-owned file without links"
            );
            ensure!(m.len() <= 16 << 20, "Configuration exceeds 16 MiB");
            Ok((Some(fs::read_to_string(path)?), m.mode() & 0o777))
        }
    }
}

impl Change {
    fn stage(&self, contents: &Option<String>) -> Result<Option<NamedTempFile>> {
        let Some(text) = contents else {
            return Ok(None);
        };
        let mut file = NamedTempFile::new_in(self.path.parent().unwrap())?;
        file.write_all(text.as_bytes())?;
        file.as_file()
            .set_permissions(fs::Permissions::from_mode(self.mode))?;
        file.as_file().sync_all()?;
        Ok(Some(file))
    }
    fn publish(&self, file: Option<NamedTempFile>, expected: &Option<String>) -> Result<()> {
        let (current, mode) = read(&self.path)?;
        ensure!(
            current == *expected && (current.is_none() || mode == self.mode),
            "Configuration changed during installation"
        );
        match file {
            None => fs::remove_file(&self.path)?,
            Some(f) if expected.is_some() => {
                f.persist(&self.path)?;
            }
            Some(f) => {
                f.persist_noclobber(&self.path)?;
            }
        }
        Ok(())
    }
}

fn apply(changes: &[Change], verify_claude: Option<(PathBuf, Value)>) -> Result<()> {
    let staged = changes
        .iter()
        .map(|c| c.stage(&c.after))
        .collect::<Result<Vec<_>>>()?;
    for (i, (change, file)) in changes.iter().zip(staged).enumerate() {
        if let Err(e) = change.publish(file, &change.before) {
            for done in changes[..i].iter().rev() {
                if let Err(err) = done
                    .stage(&done.before)
                    .and_then(|f| done.publish(f, &done.after))
                {
                    note!("Could not restore {}: {err}", done.path.display());
                }
            }
            return Err(e).with_context(|| format!("Updating {}", change.path.display()));
        }
    }
    if let Some((path, expected)) = verify_claude {
        let (current, _) = read(&path)?;
        let config = serde_json::from_str::<Value>(
            current
                .as_deref()
                .unwrap_or_default()
                .trim_start_matches('\u{feff}'),
        )
        .ok();
        ensure!(
            config.is_some_and(|v| v["mcpServers"][NAME] == expected),
            "Could not verify {NAME} in {}. Quit Claude Code and rerun rvw install",
            path.display()
        );
        say!(
            "Verified {NAME} by reading back {}. Restart Claude Code if it is running. A running client may rewrite this file.",
            path.display()
        );
    }
    Ok(())
}

fn location(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

pub async fn install(dry: bool, remove: bool) -> Result<()> {
    let home = dirs::home_dir().context("Cannot find home directory")?;
    let base = dirs::data_local_dir().context("Cannot find data directory")?;
    let mut exe = env::current_exe()?;
    // macOS gives the link that was called. Clients keep one name for the command.
    if exe.ends_with("review-master") && exe.with_file_name("rvw").is_file() {
        exe.set_file_name("rvw");
    }
    let mut server = json!({"command":exe,"args":["mcp"],"env":{"HOME":home,"XDG_DATA_HOME":base}});
    if let Ok(port) = env::var("RVW_PORT") {
        server["env"]["RVW_PORT"] = json!(port.parse::<u16>()?.to_string());
    }
    if let Some(dir) = env::var_os("XDG_CONFIG_HOME") {
        server["env"]["XDG_CONFIG_HOME"] = json!(PathBuf::from(dir));
    }
    let codex = location("CODEX_HOME").unwrap_or_else(|| home.join(".codex"));
    let gemini = location("GEMINI_CLI_HOME")
        .unwrap_or_else(|| home.clone())
        .join(".gemini");
    let claude = location("CLAUDE_CONFIG_DIR");
    let config = claude.as_ref().unwrap_or(&home).join(".claude.json");
    let mut paths = vec![codex.join("config.toml")];
    // Antigravity uses the actual home even when Gemini CLI has an override.
    let google = home.join(".gemini");
    if google.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        paths.push(google.join("config/mcp_config.json"));
    }
    // The shared directory alone does not identify the legacy client.
    let legacy = gemini.join("settings.json");
    let has_legacy = env::var_os("PATH").is_some_and(|path| {
        env::split_paths(&path).any(|dir| {
            dir.join("gemini")
                .metadata()
                .is_ok_and(|m| m.is_file() && m.mode() & 0o111 != 0)
        })
    });
    paths.push(legacy.clone());
    if config.try_exists()? || claude.unwrap_or_else(|| home.join(".claude")).is_dir() {
        paths.push(config);
    }
    let ledger = base.join("review-master/installed.json");
    let (before, mode) = read(&ledger)?;
    let mut receipts: BTreeMap<String, Value> =
        serde_json::from_str(before.as_deref().unwrap_or("{}"))?;
    let mut changes = vec![];
    let mut verify_claude = None;
    let mut detected = false;
    let mut actions = Vec::new();
    for path in paths {
        // Only an exact receipt match may be removed when Gemini disappears.
        let stale = path == legacy && !has_legacy;
        let remove = remove || stale;
        if remove && !path.to_str().is_some_and(|k| receipts.contains_key(k)) {
            continue;
        }
        let parent = path.parent().unwrap();
        if !parent.try_exists()? {
            continue;
        }
        detected |= !stale;
        if !parent.symlink_metadata()?.is_dir()
            || path
                .symlink_metadata()
                .is_ok_and(|m| !m.is_file() || m.nlink() != 1)
        {
            say!("Skipped {} (linked or special file)", path.display());
            continue;
        }
        let key = path
            .to_str()
            .context("Expected UTF-8 configuration path")?
            .to_owned();
        let (original, mode) = read(&path)?;
        let text = original.as_deref().unwrap_or_default();
        let mut receipt=receipts.get(&key).cloned().unwrap_or_else(|| {
            json!({"created":original.is_none(),"empty":text.trim_start_matches('\u{feff}').is_empty()})
        });
        let mut server = server.clone();
        if path.ends_with(".claude.json") {
            server["type"] = json!("stdio");
        }
        // Codex gives a server only the variables that it is told to, and the server
        // starts the app. The other clients pass on the display themselves.
        if path.ends_with("config.toml") && !cfg!(target_os = "macos") {
            server["env_vars"] = json!(rvw_server::DESKTOP_SESSION);
        }
        let mut edit = Edit {
            server: &server,
            receipt: &mut receipt,
            remove,
        };
        let result = if path.ends_with("config.toml") {
            edit.codex(text)
        } else {
            edit.json(text)
        };
        let next = result.with_context(|| format!("Updating {}", path.display()))?;
        if !remove
            && path.ends_with(".claude.json")
            && (next.is_some()
                || serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}'))
                    .is_ok_and(|v| v["mcpServers"][NAME] == server))
        {
            verify_claude = Some((path.clone(), server.clone()));
        }
        let Some(next) = next else {
            say!("Unchanged {}", path.display());
            continue;
        };
        let delete = remove && receipt["created"] == true && next.is_empty();
        if remove {
            receipts.remove(&key);
        } else {
            receipt["server"] = server.clone();
            receipts.insert(key, receipt);
        }
        if dry {
            let action = if remove {
                "Would remove"
            } else {
                "Would add or repair"
            };
            say!("{action} {NAME} in {}", path.display());
            if !remove {
                say!("  {server}");
            }
        }
        actions.push(if remove {
            "Removed"
        } else {
            "Added or repaired"
        });
        changes.push(Change {
            path,
            before: original,
            after: (!delete).then_some(next),
            mode,
        });
    }
    if !remove && !detected {
        say!("No supported MCP clients detected.");
    }
    if dry {
        ensure!(
            !crate::LOST.is_completed(),
            "Nothing was changed, and what would change was not shown"
        );
        return Ok(());
    }
    if !changes.is_empty() {
        data::directory()?;
        let after = if receipts.is_empty() {
            None
        } else {
            Some(serde_json::to_string(&receipts)?)
        };
        if before != after {
            changes.push(Change {
                path: ledger,
                before,
                after,
                mode,
            });
        }
    }
    apply(&changes, verify_claude)?;
    for (change, action) in changes.iter().zip(actions) {
        say!("{action} {NAME} in {}", change.path.display());
    }
    Ok(())
}
pub async fn open(target: &str, browser: bool) -> Result<()> {
    launch(target, browser, true).await.map(drop)
}
/// Where a target went.
pub enum Page {
    /// The file that pairs a browser and opens the target.
    Pair(PathBuf),
    /// The desktop app took the target.
    Window(Shown),
}
pub fn in_window(shown: Shown) -> &'static str {
    match shown {
        // One that is silent is an error before this.
        Shown::Opened | Shown::Silent => "Opened in the Review Master window.",
        Shown::Offered => {
            "Someone is typing in the Review Master window, so the page is not open yet. A notice there offers it."
        }
    }
}
pub async fn page(target: &str, browser: bool) -> Result<Page> {
    daemon::ensure_running().await?;
    let dir = data::directory()?;
    if !browser && !data::settings().in_browser() {
        return app::show(&dir, target).await.map(Page::Window);
    }
    let file = control::endpoint(&dir, &format!("pair {target}")).await?;
    ensure!(
        file.starts_with("pair-") && file.ends_with(".html") && !file.contains('/'),
        "Invalid pairing path"
    );
    Ok(Page::Pair(dir.join(file)))
}
pub fn browse(page: &Path) -> Result<()> {
    let opener = rvw_server::SYSTEM_OPENER;
    let status = rvw_server::desktop_command(opener)
        .arg(page)
        .status()
        .with_context(|| format!("Could not run {opener}"))?;
    ensure!(status.success(), "{opener} failed with {status}");
    Ok(())
}
/// Says whether a window only offers the page.
pub async fn launch(target: &str, browser: bool, announce: bool) -> Result<bool> {
    let path = match page(target, browser).await? {
        Page::Pair(path) => path,
        Page::Window(shown) => {
            if announce {
                say!("{}", in_window(shown));
            }
            return Ok(shown == Shown::Offered);
        }
    };
    if announce {
        say!(
            "To pair manually, open {} in your browser within 60 seconds.",
            path.display()
        );
    }
    browse(&path)?;
    if announce {
        say!("Asked the desktop to open the browser for pairing.");
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inline_servers_and_invalid_settings() {
        let original = "mcp_servers = { other = { command = 'x' } } # keep";
        let server = json!({"command":"rvw","args":["mcp"],"env":{"RVW_PORT":"0"}});
        let mut receipt = json!({"server":server});
        let mut edit = Edit {
            server: &server,
            receipt: &mut receipt,
            remove: false,
        };
        let next = edit.codex(original).unwrap().unwrap();
        assert!(next.ends_with(" other = { command = 'x' } } # keep"));
        assert!(edit.codex(&next).unwrap().is_none());
        edit.remove = true;
        assert_eq!(edit.codex(&next).unwrap().unwrap(), original);
        assert!(
            !edit
                .json(r#"{"mcpServers":"private"}"#)
                .unwrap_err()
                .to_string()
                .contains("private")
        );
    }
    #[test]
    fn an_entry_from_before_codex_was_told_what_to_pass_on() {
        let old = json!({"command":"/gone/rvw","args":["mcp"],"env":{"HOME":"/h"}});
        let mut new = old.clone();
        new["command"] = json!("/new/rvw");
        new["env_vars"] = json!(["DISPLAY", "XAUTHORITY"]);
        for (text, expected) in [
            (
                "[mcp_servers.review_master]\n# mine\ncommand = \"/gone/rvw\"\nargs = [\"mcp\"] # note\nenv = { HOME = \"/h\" }\n[z]\n",
                "[mcp_servers.review_master]\n# mine\ncommand = \"/new/rvw\"\nargs = [\"mcp\"]\nenv_vars = [\"DISPLAY\",\"XAUTHORITY\"] # note\nenv = { HOME = \"/h\" }\n[z]\n",
            ),
            (
                "mcp_servers = { review_master = { args = ['mcp'], command = '/gone/rvw', env = { HOME = '/h' } } }",
                "mcp_servers = { review_master = { args = ['mcp'], env_vars = [\"DISPLAY\",\"XAUTHORITY\"], command = \"/new/rvw\", env = { HOME = '/h' } } }",
            ),
        ] {
            let mut receipt = json!({"server":old});
            let mut edit = Edit {
                server: &new,
                receipt: &mut receipt,
                remove: false,
            };
            assert_eq!(edit.codex(text).unwrap().unwrap(), expected);
            *edit.receipt = json!({"server":new});
            assert!(edit.codex(expected).unwrap().is_none());
            // Names that the person added stay, also when the entry is to go.
            let own = expected.replace("\"DISPLAY\"", "\"DISPLAY\",\"MINE\"");
            assert!(edit.codex(&own).unwrap().is_none());
            edit.remove = true;
            assert!(edit.codex(&own).unwrap().is_none());
            if !text.contains('#') {
                assert_eq!(edit.codex(expected).unwrap().unwrap(), "mcp_servers = {  }");
            }
        }
    }
    #[test]
    fn claude_verification_checks_the_published_entry() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(".claude.json");
        let expected =
            json!({"type":"stdio","command":"rvw","args":["mcp"],"env":{"RVW_PORT":"0"}});
        let before = json!({"mcpServers":{NAME:expected}});
        fs::write(&path, before.to_string()).unwrap();
        // The pre-write entry matches. Only a fresh read can see the mismatch.
        let mut after = before.clone();
        after["mcpServers"][NAME]["env"]["RVW_PORT"] = json!("1");
        let change = Change {
            path: path.clone(),
            before: Some(before.to_string()),
            after: Some(after.to_string()),
            mode: fs::metadata(&path).unwrap().mode() & 0o777,
        };
        let err = apply(&[change], Some((path, expected))).unwrap_err();
        assert!(err.to_string().contains("Quit Claude Code"));
    }

    #[test]
    fn failure_during_publish_restores_previous_configurations() {
        let tmp = tempfile::tempdir().unwrap();
        let changes = ["a", "b"].map(|name| Change {
            path: tmp.path().join(name),
            before: None,
            after: Some("new".into()),
            mode: 0o600,
        });
        fs::write(&changes[1].path, "concurrent edit").unwrap();
        assert!(apply(&changes, None).is_err());
        assert!(!changes[0].path.exists());
        assert_eq!(
            fs::read_to_string(&changes[1].path).unwrap(),
            "concurrent edit"
        );
    }
}
