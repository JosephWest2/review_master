//! Edit source ranges. Even a lossless TOML tree can regroup interleaved dotted
//! keys or change line endings when printed as a whole.
use super::*;
use serde::Serialize;
use std::{fs, io::Write, ops::Range};
use toml_edit::{Document, Item, Key, Table};

fn end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |n| at + n + 1)
}

// A table-valued setting can span several headers and dotted assignments.
fn lines(t: &Table, spans: &mut Vec<Range<usize>>) {
    if !t.is_implicit() {
        spans.push(t.span().unwrap());
    }
    for (k, item) in t {
        match item {
            Item::Table(child) => lines(child, spans),
            Item::ArrayOfTables(a) => a.iter().for_each(|child| lines(child, spans)),
            _ => spans.push(t.key(k).unwrap().span().unwrap().start..item.span().unwrap().end),
        }
    }
}

fn edit(text: &mut String, scope: &str, key: &str, new: &Value, restore: &Value) -> Result<Value> {
    let doc = Document::parse(text.as_str()).map_err(|_| invalid("Invalid settings TOML"))?;
    let mut parent = doc.as_item();
    let mut path = Vec::new();
    let bom = text.len() - text.trim_start_matches('\u{feff}').len();
    let mut at = bom;
    let mut inline = false;
    let mut found = None;
    let mut parts = ["repo", scope]
        .into_iter()
        .filter(|_| !scope.is_empty())
        .chain(key.split('.'))
        .peekable();
    while let Some(part) = parts.next() {
        if key.split('.').next() == Some(part)
            && let Some(pair) = parent.as_table_like().and_then(|t| t.get_key_value(key))
        {
            path.push(Key::new(key).to_string());
            found = Some(pair);
            break;
        }
        path.push(Key::new(part).to_string());
        let Some((name, item)) = parent.as_table_like().and_then(|t| t.get_key_value(part)) else {
            path.extend(parts.map(|p| Key::new(p).to_string()));
            break;
        };
        if parts.peek().is_none() {
            found = Some((name, item));
            break;
        }
        if item.as_table().is_some_and(|t| !t.is_implicit()) {
            at = end(text, item.span().unwrap().end);
            path.clear();
        } else if item.as_inline_table().is_some_and(|t| !t.is_dotted()) {
            at = item.span().unwrap().start + 1;
            inline = true;
            path.clear();
        }
        parent = item;
    }
    let mut old = Value::Null;
    let mut removed = vec![];
    let mut remove = vec![];
    let mut replacement = None;
    if let Some((name, item)) = found {
        if let Some(t) = item.as_table() {
            lines(t, &mut remove);
            old["value"] = json!(t.clone().into_inline_table().to_string());
        } else {
            let span = item.span().unwrap();
            old["value"] = json!(&text[span.clone()]);
            if !new.is_null() && restore["lines"].is_null() {
                replacement = Some(span);
            } else {
                remove.push(name.span().unwrap().start..span.end);
            }
        }
    }
    remove.sort_by_key(|r| r.start);
    for mut r in remove.into_iter().rev() {
        if inline {
            if let Some(rest) = text[r.end..].trim_start().strip_prefix(',') {
                r.end = text.len() - rest.len();
            } else if let Some(prefix) = text[..r.start].trim_end().strip_suffix(',') {
                r.start = prefix.len();
            }
        } else {
            r.start = text[..r.start].rfind('\n').map_or(bom, |n| n + 1);
            r.end = end(text, r.end);
        }
        removed.push((r.start, text[r.clone()].to_owned()));
        text.replace_range(r, "");
    }
    // Offsets belong only to this version of the surrounding source. After
    // another edit use the live table and the saved spelling of the value.
    let context = || blake3::hash(text.as_bytes()).to_hex().to_string();
    if !removed.is_empty() {
        old["lines"] = json!(removed);
        old["context"] = json!(context());
    }
    if !new.is_null() {
        if let Some(saved) = restore["lines"].as_array()
            && restore["context"] == context()
        {
            for line in saved.iter().rev() {
                text.insert_str(
                    line[0].as_u64().unwrap() as usize,
                    line[1].as_str().unwrap(),
                );
            }
        } else {
            let value = match restore["value"].as_str() {
                Some(v) => v.to_owned(),
                None => new
                    .serialize(toml_edit::ser::ValueSerializer::new())
                    .map_err(|_| invalid("Cannot store these settings in TOML"))?
                    .to_string(),
            };
            if let Some(span) = replacement {
                text.replace_range(span, &value);
            } else {
                let line = format!("{} = {value}", path.join("."));
                let line = if inline {
                    format!("{line}, ")
                } else if at > 0 && !text[..at].ends_with('\n') {
                    format!("\n{line}\n")
                } else {
                    format!("{line}\n")
                };
                text.insert_str(at, &line);
            }
        }
    }
    Ok(old)
}

fn conflict() -> Error {
    Error::SettingsConflict("config.toml changed. Check the file and retry.".into())
}

pub(super) struct Staged {
    base: Option<String>,
    pub text: String,
    undo: Value,
    tmp: tempfile::NamedTempFile,
}

impl Staged {
    pub fn new(
        dir: &Path,
        base: Option<String>,
        mut changes: Vec<Value>,
        restore: &Value,
        mut expected: User,
    ) -> Result<Self> {
        let mut text = base.clone().unwrap_or_default();
        let mut undo = json!({"reverse": restore["reverse"] != true});
        if restore["reverse"] == true {
            changes.reverse();
        }
        for c in changes {
            let scope = c["scope"].as_str().unwrap();
            let key = c["key"].as_str().unwrap();
            if key != SECRET {
                undo[scope][key] = edit(&mut text, scope, key, &c["new"], &restore[scope][key])?;
            }
        }
        if text.len() > 2 << 20 {
            return Err(invalid("Settings file exceeds 2 MiB"));
        }
        put(&mut expected, "", SECRET, Value::Null);
        if User::parse(dir, &text)?.0 != expected {
            return Err(conflict());
        }
        fs::create_dir_all(dir)?;
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(text.as_bytes())?;
        tmp.as_file().sync_all()?;
        Ok(Self {
            base,
            text,
            undo,
            tmp,
        })
    }

    pub fn publish(self, dir: &Path) -> Result<Value> {
        if self.base.is_some() {
            self.tmp
                .as_file()
                .set_permissions(dir.join("config.toml").symlink_metadata()?.permissions())?;
        }
        if layers::source(dir)? != self.base {
            return Err(conflict());
        }
        self.tmp
            .persist(dir.join("config.toml"))
            .map_err(|e| e.error)?;
        Ok(self.undo)
    }
}
