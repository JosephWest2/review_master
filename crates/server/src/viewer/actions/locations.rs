use super::*;
use std::collections::BTreeMap;

#[derive(Deserialize, Serialize, Clone, Default)]
#[serde(rename_all = "lowercase")]
enum Side {
    #[default]
    Head,
    Base,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Place {
    path: String,
    #[serde(default)]
    side: Side,
    lines: [i64; 2],
    #[serde(default)]
    quote: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    narration: Option<String>,
}

pub(super) fn places(input: &Value, notes: bool, tour: bool) -> Result<Vec<Place>> {
    let places: Vec<Place> = decode(input.clone())?;
    if !(1..=256).contains(&places.len()) {
        return Err(invalid("Give 1 to 256 locations"));
    }
    for p in &places {
        if p.path.is_empty() {
            return Err(invalid("Give a file path"));
        }
        if notes
            && (p.body.as_ref().is_none_or(|s| s.trim().is_empty())
                || p.narration.is_some()
                || p.reason.is_some())
        {
            return Err(invalid("Give each note a body"));
        }
        if !notes && p.body.is_some() {
            return Err(invalid("Use reason or narration for a location"));
        }
        if tour && p.narration.as_ref().is_none_or(|s| s.trim().is_empty()) {
            return Err(invalid("Give each tour stop narration"));
        }
    }
    Ok(places)
}

// Match once in the entire side, including overlapping occurrences. The
// quote anchors the start, never an arbitrary line inside a broad range.
fn locate(text: &str, lines: [i64; 2], quote: &str) -> Option<[i64; 2]> {
    let [first, last] = lines;
    if first < 1 || last < first || quote.trim().is_empty() {
        return None;
    }
    let quote = quote.replace("\r\n", "\n");
    let offset = text.find(&quote)?;
    if text[offset + quote.chars().next()?.len_utf8()..].contains(&quote) {
        return None;
    }
    let start = text[..offset].bytes().filter(|&b| b == b'\n').count() as i64 + 1;
    let end = start.checked_add(last - first)?;
    if start.abs_diff(first) > 80
        || end > text.lines().count() as i64
        || quote.lines().count() as i64 > last - first + 1
    {
        return None;
    }
    Some([start, end])
}

impl Api {
    pub(super) async fn check_places(
        &self,
        repo: String,
        rev: Revision,
        places: Vec<Place>,
    ) -> Result<Vec<Value>> {
        if places.is_empty() {
            return Ok(vec![]);
        }
        let permit = self
            .viewer
            .capacity
            .clone()
            .acquire_owned()
            .await
            .expect("viewer remains open");
        let code = self.code.clone();
        let viewer = self.viewer.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let reader = code.reader(&repo).map_err(read_error)?;
            let mut groups = BTreeMap::new();
            let mut result = Vec::new();
            for (i, place) in places.iter().enumerate() {
                let mut entry = json!(place);
                entry["status"] = json!("unverified");
                entry["problem"] = json!("No such file in this version");
                result.push(entry);
                groups
                    .entry((&place.path, matches!(place.side, Side::Base)))
                    .or_insert_with(Vec::new)
                    .push(i);
            }
            let mut check = |indices: Vec<usize>, text: Option<&str>| {
                for i in indices {
                    let p = &places[i];
                    let Some(text) = text else {
                        result[i]["problem"] = json!("Not a file that is shown as text");
                        continue;
                    };
                    // A note is kept for later versions, where only its quote can
                    // tell that its lines moved.
                    let quoted = !p.quote.trim().is_empty() || p.body.is_some();
                    let [first, last] = p.lines;
                    let lines = if quoted {
                        locate(text, p.lines, &p.quote)
                    } else {
                        let there = 0 < first && first <= last;
                        (there && last <= text.lines().count() as i64).then_some(p.lines)
                    };
                    if let Some(lines) = lines {
                        result[i].as_object_mut().unwrap().remove("problem");
                        result[i]["status"] = json!(if lines == p.lines {
                            "found"
                        } else {
                            "corrected"
                        });
                        result[i]["lines"] = json!(lines);
                    } else {
                        result[i]["problem"] = json!(if p.quote.trim().is_empty() && quoted {
                            "A note needs a quote"
                        } else if quoted {
                            "Its quote does not match one place here"
                        } else {
                            "The file does not have these lines"
                        });
                    }
                }
            };
            // Repeated calls and note refreshes check immutable side text
            // directly. Include both manifests and reader limits in the key.
            let mut missing = vec![];
            for ((path, base), indices) in groups {
                let key = (rows::FileKey::new(&reader, &rev, path)?, base);
                if let Some(text) = viewer.quotes.get(&key) {
                    check(indices, Some(&text))
                } else {
                    missing.push((path, base, key, indices));
                }
            }
            if missing.is_empty() {
                return Ok(result);
            }
            // Decode the manifests and compute rename aliases once for the
            // whole list. Quotes need the displayed rows, without highlighting.
            with_view(&reader, &rev, |view| {
                for (path, base, key, indices) in missing {
                    let (before, after) = view.entries(path);
                    if (if base { before } else { after }).is_none() {
                        continue;
                    }
                    if before.into_iter().chain(after).any(|e| e.mode == 0o120000) {
                        check(indices, None);
                        continue;
                    }
                    let file = view.rows(path).map_err(read_error)?;
                    use rvw_git::Notice::{Binary, InvalidUtf8, Large, Submodule};
                    let unread = [Binary, InvalidUtf8, Large, Submodule];
                    if file.notices.iter().any(|notice| unread.contains(notice)) {
                        check(indices, None);
                        continue;
                    }
                    let mut text = String::new();
                    for row in file.rows {
                        if (if base { row.base } else { row.head }).is_some() {
                            text.push_str(&row.text);
                            if !row.ending.is_empty() {
                                text.push('\n');
                            }
                        }
                    }
                    check(indices, Some(&text));
                    let bytes = text.capacity();
                    viewer.quotes.insert(key, text, bytes, 2 << 20);
                }
                Ok(())
            })?;
            Ok(result)
        })
        .await
        .map_err(|_| Error::Panic)?
    }
}

#[cfg(test)]
mod tests {
    use super::locate;
    #[test]
    fn unique_checked_ranges_only() {
        let text = "😀abc\n東京🦀\nmore\nabc\n";
        assert_eq!(locate(text, [2, 3], "東京🦀\r\nmore"), Some([2, 3]));
        assert_eq!(locate(text, [1, 2], "京🦀"), Some([2, 3]));
        assert_eq!(locate(text, [8, 8], "😀"), Some([1, 1]));
        for q in ["abc", "", " ", "vanished", "東京🦀\nmore"] {
            assert_eq!(locate(text, [2, 2], q), None);
        }
        for lines in [[-1, 1], [0, 0], [3, 2], [2, 5], [100, 100], [1, i64::MAX]] {
            assert_eq!(locate(text, lines, "東京"), None);
        }
        assert_eq!(locate("aaaa", [1, 1], "aaa"), None);
    }
}
