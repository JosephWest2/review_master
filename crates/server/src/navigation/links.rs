//! Follows saved symlinks by the text they were saved with, never on disk.
use super::*;

/// The text of every saved link short enough to be a path.
pub(crate) fn link_texts<'a>(
    reader: &Reader,
    snapshot: &'a Snapshot,
) -> anyhow::Result<HashMap<&'a str, String>> {
    let links = snapshot.files().iter();
    let links: Vec<_> = links
        .filter(|(_, e)| e.mode == 0o120000 && e.size <= 4096)
        .map(|(p, _)| p.as_str())
        .collect();
    let texts = reader.link_texts(snapshot, &links)?;
    let texts = links.into_iter().zip(texts);
    Ok(texts
        .filter_map(|(p, text)| Some((p, String::from_utf8(text?.to_vec()).ok()?)))
        .collect())
}

fn saved_directory(snapshot: &Snapshot, path: &str) -> bool {
    let prefix = format!("{path}/");
    let mut below = snapshot.files().range(prefix.clone()..);
    below.next().is_some_and(|(p, _)| p.starts_with(&prefix))
}

/// Where a path leads once saved links are followed. None when that is
/// outside the repository or cannot be told. The result may be unsaved.
pub(crate) fn through_links(
    snapshot: &Snapshot,
    links: &HashMap<&str, String>,
    path: &str,
) -> Option<String> {
    if path.starts_with('/') || path.len() > 4096 {
        return None;
    }
    let mut at = String::new();
    let mut remaining: Vec<_> = path.split('/').rev().collect();
    let mut hops = 0;
    while let Some(part) = remaining.pop() {
        match part {
            "" | "." => continue,
            // An unsaved directory can be a link on disk, and its parent is
            // then somewhere else.
            ".." if at.is_empty() || !saved_directory(snapshot, &at) => return None,
            ".." => at.truncate(at.rfind('/').unwrap_or(0)),
            component => {
                let base = at.len();
                if base > 0 {
                    at.push('/');
                }
                at.push_str(component);
                if at.len() > 4096 {
                    return None;
                }
                let Some(entry) = snapshot.files().get(&at) else {
                    continue;
                };
                if entry.mode == 0o120000 {
                    let target = links.get(at.as_str())?;
                    hops += 1;
                    if hops > 40 || target.starts_with('/') {
                        return None;
                    }
                    at.truncate(base);
                    remaining.extend(target.split('/').rev());
                } else if !matches!(entry.mode, 0o100644 | 0o100755) || !remaining.is_empty() {
                    return None;
                }
            }
        }
    }
    Some(at)
}
