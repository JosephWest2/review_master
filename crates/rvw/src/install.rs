//! Only add an absent entry. Never rewrite the user's config from parsed
//! values, follow links, inspect auth files or replace an existing server.
use crate::{control, daemon, data};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{json, value::RawValue};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Read, Write},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
    process::{Command, Stdio},
};
use tempfile::NamedTempFile;

const NAME: &str = "review_master";

fn codex(text: &str, exe: &str) -> Result<Option<String>> {
    let parse = |s| {
        toml_edit::Document::parse(s)
            .map_err(|_| anyhow::anyhow!("Cannot safely extend this TOML file"))
    };
    let doc = parse(text)?;
    if doc.get("mcp_servers").and_then(|t| t.get(NAME)).is_some() {
        return Ok(None);
    }
    let command = toml_edit::Value::from(exe);
    let next = if let Some(table) = doc.get("mcp_servers").and_then(|t| t.as_inline_table()) {
        let start = table.span().context("Missing inline table span")?.start + 1;
        let mut next = text.to_owned();
        let comma = if table.is_empty() { "" } else { "," };
        next.insert_str(
            start,
            &format!(r#"{NAME} = {{ command = {command}, args = ["mcp"] }}{comma}"#),
        );
        next
    } else {
        format!("{text}\n[mcp_servers.{NAME}]\ncommand = {command}\nargs = [\"mcp\"]\n")
    };
    toml_edit::Document::parse(next.as_str())
        .map_err(|_| anyhow::anyhow!("Cannot safely append a server table"))?;
    Ok(Some(next))
}

// Borrow raw spans. Insert just after the opening brace of the selected
// object, leaving all other bytes (including unusual escaping) intact.
fn gemini(text: &str, exe: &str) -> Result<Option<String>> {
    type Object<'a> = BTreeMap<String, &'a RawValue>;
    let text = if text.is_empty() { "{}" } else { text };
    let invalid = |_| anyhow::anyhow!("Expected a JSON object in settings.json");
    let root: Object = serde_json::from_str(text).map_err(invalid)?;
    let server = json!({"command":exe,"args":["mcp"]});
    let (object, addition, comma) = if let Some(raw) = root.get("mcpServers") {
        let servers: Object = serde_json::from_str(raw.get()).map_err(invalid)?;
        if servers.contains_key(NAME) {
            return Ok(None);
        }
        (
            raw.get(),
            format!("\"{NAME}\":{server}"),
            !servers.is_empty(),
        )
    } else {
        (
            text.trim_start(),
            format!("\"mcpServers\":{{\"{NAME}\":{server}}}"),
            !root.is_empty(),
        )
    };
    let at = object.as_ptr() as usize - text.as_ptr() as usize + 1;
    let mut next = text.to_owned();
    next.insert_str(at, &format!("{addition}{}", if comma { "," } else { "" }));
    Ok(Some(next))
}

type Edit = fn(&str, &str) -> Result<Option<String>>;
fn configure(dir: &Path, file: &str, edit: Edit, exe: &str, dry: bool) -> Result<()> {
    match dir.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
        Ok(m) if !m.is_dir() => {
            println!("Skipped {} (not a regular client directory)", dir.display());
            return Ok(());
        }
        _ => {}
    }
    let path = dir.join(file);
    let mut text = String::new();
    let original = match path.symlink_metadata() {
        Ok(m) if !m.is_file() || m.nlink() != 1 => {
            println!("Skipped {} (linked or special file)", path.display());
            return Ok(());
        }
        Ok(m) => {
            ensure!(m.len() <= 16 << 20, "Configuration exceeds 16 MiB");
            let mut file = fs::File::open(&path)?;
            file.read_to_string(&mut text)?;
            Some(m)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let Some(next) = edit(&text, exe)? else {
        println!("Unchanged {} ({NAME} already present)", path.display());
        return Ok(());
    };
    if !dry {
        let mut temp = NamedTempFile::new_in(dir)?;
        temp.write_all(next.as_bytes())?;
        if let Some(m) = &original {
            temp.as_file()
                .set_permissions(fs::Permissions::from_mode(m.mode() & 0o777))?;
        }
        temp.as_file().sync_all()?;
        if let Some(m) = original {
            let current = path.symlink_metadata()?;
            ensure!(
                current.ino() == m.ino()
                    && current.dev() == m.dev()
                    && current.modified()? == m.modified()?
                    && current.len() == m.len(),
                "Configuration changed during installation"
            );
            temp.persist(&path)?;
        } else {
            temp.persist_noclobber(&path)?;
        }
    }
    println!(
        "{} {NAME} ({exe} mcp) to {}",
        if dry { "Would add" } else { "Added" },
        path.display()
    );
    Ok(())
}

pub async fn install(dry: bool) -> Result<()> {
    let home = dirs::home_dir().context("Cannot find home directory")?;
    let exe = env::current_exe()?;
    let exe = exe.to_str().context("Expected a UTF-8 executable path")?;
    for (dir, file, edit) in [
        (".codex", "config.toml", codex as Edit),
        (".gemini", "settings.json", gemini as Edit),
    ] {
        configure(&home.join(dir), file, edit, exe, dry)
            .with_context(|| format!("Updating {dir}/{file}"))?;
    }
    if dry {
        println!("Would start the daemon on demand and open the browser for pairing");
        return Ok(());
    }
    open(None).await
}

pub async fn open(review: Option<&String>) -> Result<()> {
    if let Some(id) = review
        && !id
            .strip_prefix("rv_")
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        bail!("Expected a review id such as rv_1")
    }
    daemon::ensure_running().await?;
    let (port, ticket) = control::endpoint(&data::directory()?, true).await?;
    let origin = format!("http://{}", rvw_server::address(port));
    let path = review.map_or(String::new(), |id| format!("/{id}"));
    let url = format!("{origin}/pair#{}{path}", ticket.unwrap());
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let status = Command::new(opener)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .context("Could not launch the browser")?;
    ensure!(status.success(), "Could not open the browser");
    println!("Opened {origin}/ for browser pairing");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_servers_and_invalid_settings() {
        let original = "mcp_servers = { other = { command = 'x' } } # keep";
        let next = codex(original, "rvw").unwrap().unwrap();
        assert!(next.ends_with(" other = { command = 'x' } } # keep"));
        assert!(codex(&next, "rvw").unwrap().is_none());
        assert!(
            !gemini(r#"{"mcpServers":"private"}"#, "rvw")
                .unwrap_err()
                .to_string()
                .contains("private")
        );
    }
}
