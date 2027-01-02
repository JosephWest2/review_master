//! Edit source ranges. Even a lossless TOML tree can regroup interleaved dotted
//! keys or change line endings when printed as a whole.
use super::*;
use serde::Serialize;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, fchown};
use std::{fs, io::Write, ops::Range};
use toml_edit::{Document, Item, Key, Table};
use xattr::FileExt;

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

pub(super) fn undo_conflict(key: &str, restore: &Value, reason: &str) -> Error {
    let action = if let Some(lines) = restore["lines"].as_array() {
        lines.iter().rev().map(|l| l[1].as_str().unwrap()).collect()
    } else if let Some(value) = restore["value"].as_str() {
        format!("{key} = {value}")
    } else {
        format!("unset {key}")
    };
    Error::SettingsConflict(format!(
        "Cannot undo {key}: {reason}. To restore it by hand: {action}"
    ))
}

// Registry values have no null members. JSON's one-line spelling works for
// them in TOML with an equals sign between key and value and DEL escaped.
fn inline_value(value: &Value) -> Result<String> {
    struct Inline;
    impl serde_json::ser::Formatter for Inline {
        fn begin_object_value<W: Write + ?Sized>(&mut self, w: &mut W) -> std::io::Result<()> {
            w.write_all(b" = ")
        }
    }
    let mut buf = Vec::new();
    value.serialize(&mut serde_json::Serializer::with_formatter(
        &mut buf, Inline,
    ))?;
    Ok(String::from_utf8(buf).unwrap().replace('\u{7f}', "\\u007f"))
}

fn edit(text: &mut String, scope: &str, key: &str, new: &Value, restore: &Value) -> Result<Value> {
    let doc = Document::parse(text.as_str()).map_err(|_| invalid("Invalid settings TOML"))?;
    let unsupported = |name: &Key| {
        let line = text[..name.span().unwrap().start].matches('\n').count() + 1;
        invalid(format!(
            "Cannot change {key} in place with the layout on line {line}. Please edit config.toml by hand."
        ))
    };
    let mut parent = doc.as_item();
    let mut path = Vec::new();
    let bom = text.len() - text.trim_start_matches('\u{feff}').len();
    let mut at = bom;
    let mut inline = false;
    let mut found = None;
    let mut dotted = Vec::<&str>::new();
    let mut parts = ["repo", scope]
        .into_iter()
        .filter(|_| !scope.is_empty())
        .chain(key.split('.'))
        .peekable();
    while let Some(part) = parts.next() {
        let table = parent.as_table_like().ok_or_else(|| layout(key))?;
        let child = table.get_key_value(part);
        // Carry quoted siblings down the path, even after finding the exact key.
        dotted = dotted
            .into_iter()
            .chain(table.iter().map(|(n, _)| n))
            .filter_map(|n| n.strip_prefix(part)?.strip_prefix('.'))
            .collect();
        if let Some((name, item)) = child
            && let Some(&next) = parts.peek()
            && let Some(t) = item.as_inline_table()
            && (t.is_dotted()
                || text[item.span().unwrap()].contains('\n')
                || !dotted.is_empty()
                || (parts.clone().nth(1).is_some() && !t.contains_key(next)))
        {
            return Err(unsupported(name));
        }
        if key.split('.').next() == Some(part)
            && let Some(pair) = table.get_key_value(key)
        {
            path.push(Key::new(key).to_string());
            found = Some(pair);
        }
        if found.is_some() {
            let Some((_, item)) = child else { break };
            parent = item;
            continue;
        }
        path.push(Key::new(part).to_string());
        let Some((name, item)) = child else {
            let suffix = std::iter::once(part)
                .chain(parts.clone())
                .collect::<Vec<_>>()
                .join(".");
            if let Some((name, _)) = table.get_key_value(&suffix) {
                return Err(unsupported(name));
            }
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
        } else if item.is_inline_table() {
            at = item.span().unwrap().start + 1;
            inline = true;
            path.clear();
        }
        parent = item;
    }
    let mut old = json!({"inline":inline});
    // Undo also puts back a value that has no effect.
    let write = !new.is_null() || restore["value"].is_string();
    let mut removed = vec![];
    let mut remove = vec![];
    let mut replacement = None;
    if let Some((name, item)) = found {
        if item.as_inline_table().is_some_and(|t| t.is_dotted()) {
            return Err(unsupported(name));
        }
        if let Some(t) = item.as_table() {
            lines(t, &mut remove);
            old["value"] = json!(t.clone().into_inline_table().to_string());
        } else {
            let span = item.span().unwrap();
            old["value"] = json!(&text[span.clone()]);
            remove.push(name.span().unwrap().start..span.end);
            if write && restore["lines"].is_null() {
                replacement = Some(span);
            }
        }
    }
    let refuse = |reason: &str| undo_conflict(key, restore, reason);
    if restore["inline"].as_bool().is_some_and(|was| was != inline) {
        return Err(refuse("the assignment layout changed"));
    }
    let mut current = vec![];
    let mut written = vec![];
    let mut assignment = None;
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
        current.push(hash(&text[r.clone()]));
        if let Some(span) = replacement.take() {
            assignment = Some((span, r));
            break;
        }
        // Reclaim our separator only if the same unterminated header would be last.
        if let Some(before) = restore["separator"].as_str()
            && r.end == text.len()
            && let Some(prefix) = text[..r.start].strip_suffix('\n')
            && hash(prefix) == before
        {
            r.start = prefix.len();
        }
        // The parent header can follow the section we are replacing.
        if r.end <= at {
            at -= r.len();
        }
        removed.push((r.start, text[r.clone()].to_owned()));
        text.replace_range(r, "");
    }
    if !restore["exact"].is_null() && restore["exact"] != json!(current)
        || restore["written"]
            .as_str()
            .is_some_and(|v| old["value"] != v)
    {
        return Err(refuse("the assignment changed in config.toml"));
    }
    // Anchor to the preceding line and any interleaved text. The next
    // assignment can change independently of this one.
    if let Some(&(first, _)) = removed.last() {
        let last = removed[0].0 - removed.iter().skip(1).map(|(_, s)| s.len()).sum::<usize>();
        let left = text[..first]
            .trim_end_matches('\n')
            .rfind('\n')
            .map_or(0, |n| n + 1);
        let right = if first == 0 || inline {
            end(text, last)
        } else {
            last
        };
        old["anchor"] = json!([first - left, right - left, hash(&text[left..right])]);
        old["lines"] = json!(removed);
        old["context"] = json!(hash(text));
    }
    if write {
        if let Some(saved) = restore["lines"].as_array() {
            let inline = restore["inline"]
                .as_bool()
                .ok_or_else(|| refuse("the original layout is unknown"))?;
            let shift = relocate(text, restore)
                .ok_or_else(|| refuse("the original position is unclear"))?;
            for line in saved.iter().rev() {
                let pos = (line[0].as_u64().unwrap() as usize)
                    .checked_add_signed(shift)
                    .unwrap();
                let mut source = line[1].as_str().unwrap().to_owned();
                if !inline && pos < text.len() && !source.ends_with('\n') {
                    source.push_str(if text[..pos].ends_with("\r\n") {
                        "\r\n"
                    } else {
                        "\n"
                    });
                }
                written.push(insert_assignment(text, pos, &source, &mut old));
            }
            written.reverse();
        } else {
            let value = match restore["value"].as_str() {
                Some(v) if inline && v.contains(['\n', '\r']) => return Err(layout(key)),
                Some(v) => v.to_owned(),
                None if inline => inline_value(new)?,
                None => new
                    .serialize(toml_edit::ser::ValueSerializer::new())
                    .map_err(|_| invalid("Cannot store these settings in TOML"))?
                    .to_string(),
            };
            if let Some((span, mut assignment)) = assignment {
                assignment.end = assignment.end - span.len() + value.len();
                text.replace_range(span, &value);
                written.push(hash(&text[assignment]));
            } else {
                let line = format!("{} = {value}", path.join("."));
                let line = if inline {
                    format!("{line},")
                } else if at > bom && !text[..at].ends_with('\n') {
                    format!("\n{line}\n")
                } else {
                    format!("{line}\n")
                };
                written.push(insert_assignment(text, at, &line, &mut old));
            }
        }
    }
    old["exact"] = json!(written);
    Ok(old)
}

fn insert_assignment(text: &mut String, pos: usize, line: &str, old: &mut Value) -> String {
    if line.starts_with('\n') {
        old["separator"] = json!(hash(text));
    }
    text.insert_str(pos, line);
    hash(line.trim_start_matches('\n'))
}

fn hash(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_string()
}

fn relocate(text: &str, restore: &Value) -> Option<isize> {
    if restore["context"] == hash(text) {
        return Some(0);
    }
    let anchor = &restore["anchor"];
    let offset = anchor[0].as_u64()? as usize;
    let len = anchor[1].as_u64()? as usize;
    if len == 0 {
        return (text.ends_with('\n')
            && text
                .lines()
                .all(|l| l.trim().is_empty() || l.trim_start().starts_with('#')))
        .then_some(text.len() as isize);
    }
    let mut matches = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .filter(|i| {
            text.get(*i..*i + len)
                .is_some_and(|slice| hash(slice) == anchor[2])
        });
    let original = restore["lines"].as_array()?.last()?[0].as_i64()?;
    let shift = (matches.next()? + offset) as isize - original as isize;
    matches.next().is_none().then_some(shift)
}

/// Repeats the changes of a batch to name the first one that the file cannot take.
fn refused(dir: &Path, base: &str, changes: &[Value], restore: &Value) -> Error {
    let mut text = base.to_owned();
    let mut expected = User::parse(dir, base).map_or_else(|_| User::default(), |p| p.user);
    for (i, c) in changes.iter().enumerate() {
        let [scope, key] = ["scope", "key"].map(|name| c[name].as_str().unwrap());
        apply_changes(&mut expected, std::slice::from_ref(c));
        if edit(&mut text, scope, key, &c["new"], &restore[scope][key]).is_err()
            || !keeps_the_rest(dir, base, &text, &changes[..=i], expected.clone())
        {
            return layout(key);
        }
    }
    layout("these settings")
}

/// Whether the text has the expected settings, and still the entries of `base`
/// that have no effect.
fn keeps_the_rest(
    dir: &Path,
    base: &str,
    text: &str,
    changes: &[Value],
    mut expected: User,
) -> bool {
    let (Ok(before), Ok(mut after)) = (User::parse(dir, base), User::parse(dir, text)) else {
        return false;
    };
    let changed = |scope: &str, key: &str| {
        changes
            .iter()
            .any(|c| c["scope"] == scope && c["key"] == key)
    };
    // An address can be in use that the file no longer has. See `read_file`.
    if !changed("", ADDRESS) && at(&before.user, "", ADDRESS).is_null() {
        put(&mut expected, "", ADDRESS, Value::Null);
    }
    // A change can give an entry its effect: a default whose option set it adds.
    // The next read of the file applies that.
    for p in &before.problems {
        if !changed(&p.scope, &p.key) && at(&before.user, &p.scope, &p.key).is_null() {
            put(&mut after.user, &p.scope, &p.key, Value::Null);
        }
    }
    let ignored = |parsed: &layers::Parsed| {
        let names = parsed.problems.iter().filter(|p| p.value.is_none());
        names
            .map(|p| (p.scope.clone(), p.key.clone()))
            .collect::<Vec<_>>()
    };
    after.user == expected && ignored(&before) == ignored(&after)
}

fn layout(key: &str) -> Error {
    invalid(format!(
        "Cannot change {key} in place with this layout. Please edit config.toml by hand."
    ))
}

fn conflict(name: &str) -> Error {
    Error::SettingsConflict(format!("{name} changed. Check the file and retry."))
}

/// The next contents of a file in the settings directory.
struct Replacement {
    name: &'static str,
    base: Option<String>,
    text: String,
    target: PathBuf,
    tmp: tempfile::NamedTempFile,
}

/// All the files of one batch. They change together or not at all.
pub(super) struct Staged {
    /// What config.toml then holds.
    pub text: Option<String>,
    undo: Value,
    files: Vec<Replacement>,
}

impl Staged {
    pub fn new(
        dir: &Path,
        base: Option<String>,
        mut changes: Vec<Value>,
        restore: &Value,
        mut expected: User,
    ) -> Result<Self> {
        let mut staged = Self {
            text: base.clone(),
            undo: Value::Null,
            files: vec![],
        };
        let css = changes
            .iter()
            .position(|c| c["key"] == STYLESHEET)
            .map(|at| changes.remove(at));
        changes.retain(|c| c["key"] != SECRET);
        if !changes.is_empty() {
            let mut text = base.clone().unwrap_or_default();
            let mut undo = json!({"reverse": restore["reverse"] != true});
            if restore["reverse"] == true {
                changes.reverse();
            }
            for c in &changes {
                let scope = c["scope"].as_str().unwrap();
                let key = c["key"].as_str().unwrap();
                let old = edit(&mut text, scope, key, &c["new"], &restore[scope][key])?;
                if !restore.is_null()
                    && !restore[scope][key]["value"]
                        .as_str()
                        .is_some_and(|v| v.starts_with('{'))
                    && key.starts_with("guidance.")
                    && old["value"].as_str().is_some_and(|v| v.starts_with('{'))
                {
                    return Err(invalid(
                        "Undo would disconnect a Markdown reference. Edit the Markdown file directly.",
                    ));
                }
                undo[scope][key] = old;
            }
            if text.len() > 2 << 20 {
                return Err(invalid("Settings file exceeds 2 MiB"));
            }
            put(&mut expected, "", SECRET, Value::Null);
            put(&mut expected, "", STYLESHEET, Value::Null);
            let before = base.as_deref().unwrap_or_default();
            if !keeps_the_rest(dir, before, &text, &changes, expected) {
                return Err(refused(dir, before, &changes, restore));
            }
            staged.text = Some(text.clone());
            staged.undo = undo;
            staged
                .files
                .push(Replacement::new(dir, layers::CONFIG_FILE, base, text)?);
        }
        if let Some(css) = css {
            let name = layers::STYLESHEET_FILE;
            // Never replace text that could not be read, and so is not in the history.
            let base = layers::source(dir, name).map_err(|e| {
                Error::SettingsConflict(format!("Cannot read {name}, so it was kept. {e}"))
            })?;
            if base.as_deref().unwrap_or_default() != css["old"].as_str().unwrap_or_default() {
                return Err(conflict(name));
            }
            let text = css["new"].as_str().unwrap_or_default().to_owned();
            staged.files.push(Replacement::new(dir, name, base, text)?);
        }
        Ok(staged)
    }

    pub fn publish(self, dir: &Path) -> Result<Value> {
        let mut done = vec![];
        for file in self.files {
            let (name, base, text) = (file.name, file.base.clone(), file.text.clone());
            if let Err(error) = file.publish(dir) {
                for (name, base, text) in done {
                    put_back(dir, name, base, text)?;
                }
                return Err(error);
            }
            done.push((name, base, text));
        }
        Ok(self.undo)
    }
}

pub(super) fn put_back(
    dir: &Path,
    name: &'static str,
    base: Option<String>,
    text: String,
) -> Result<()> {
    match base {
        Some(base) => Replacement::new(dir, name, Some(text), base)?.publish(dir),
        // Follows no link, so what goes is the file that was written here.
        None if layers::read(&dir.join(name)).is_ok_and(|now| now == text) => {
            let path = dir.join(name);
            fs::remove_file(&path).map_err(|e| Error::file("remove", &path, &e))
        }
        None => Err(conflict(name)),
    }
}

impl Replacement {
    fn new(dir: &Path, name: &'static str, base: Option<String>, text: String) -> Result<Self> {
        fs::create_dir_all(dir).map_err(|e| Error::file("create", dir, &e))?;
        let target = layers::target(dir, name)?;
        let write = || {
            let mut tmp = tempfile::NamedTempFile::new_in(target.parent().unwrap())?;
            tmp.write_all(text.as_bytes())?;
            tmp.as_file().sync_all()?;
            Ok(tmp)
        };
        let tmp = write().map_err(|e| Error::file("save", &target, &e))?;
        Ok(Self {
            name,
            base,
            text,
            target,
            tmp,
        })
    }

    fn publish(self, dir: &Path) -> Result<()> {
        if layers::target(dir, self.name)? != self.target {
            return Err(conflict(self.name));
        }
        // The new file takes the place of the old one, so it needs the same.
        let metadata = || -> std::io::Result<()> {
            let file = fs::File::options()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(&self.target)?;
            let meta = file.metadata()?;
            let tmp = self.tmp.as_file();
            let owner = tmp.metadata()?;
            if (meta.uid(), meta.gid()) != (owner.uid(), owner.gid()) {
                fchown(tmp, Some(meta.uid()), Some(meta.gid()))?;
            }
            tmp.set_permissions(meta.permissions())?;
            for name in file.list_xattr()? {
                if let Some(value) = file.get_xattr(&name)?
                    && tmp.get_xattr(&name)?.as_ref() != Some(&value)
                {
                    tmp.set_xattr(name, &value)?;
                }
            }
            Ok(())
        };
        if self.base.is_some() {
            metadata().map_err(|e| {
                Error::File(format!(
                    "Cannot save {}: its owner, permissions and extended attributes could not be copied to the new version ({}). Make the file writable, or edit it by hand",
                    self.target.display(),
                    e.kind()
                ))
            })?;
        }
        if layers::source(dir, self.name)? != self.base {
            return Err(conflict(self.name));
        }
        let saved = self.tmp.persist(&self.target);
        saved.map_err(|e| Error::file("save", &self.target, &e.error))?;
        Ok(())
    }
}
