use super::*;
use crate::repository::path_ok;
use std::collections::BTreeSet;

// A pruned historical object cannot establish continuity. Keep validating
// the new snapshot normally and propagate timeouts and corrupt data.
pub(super) fn history<T>(result: Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(e)
            if e.downcast_ref::<std::io::Error>()
                .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound) =>
        {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

type Range = [usize; 2];
#[derive(Default, Serialize, Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
struct Target {
    path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    symbol: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lines: Vec<Range>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    base_lines: Vec<Range>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    missing: bool,
}
impl Target {
    fn parse(value: &Value) -> Result<Self> {
        let mut t: Self = serde_json::from_value(value.clone())?;
        t.path = t.path.trim_start_matches("./").to_owned();
        path_ok(&t.path)?;
        ensure!(t.lines.len() + t.base_lines.len() <= 256, "too many ranges");
        for ranges in [&mut t.lines, &mut t.base_lines] {
            for [start, end] in ranges.iter() {
                ensure!(
                    *start > 0 && start <= end,
                    "expected one-based inclusive ranges"
                );
            }
            ranges.sort_unstable();
            ranges.dedup();
        }
        Ok(t)
    }
    fn whole(&self) -> bool {
        self.lines.is_empty() && self.base_lines.is_empty()
    }
    fn selects(&self, row: &Row) -> bool {
        self.whole() || contains(&self.lines, row.head) || contains(&self.base_lines, row.base)
    }
}
fn contains(ranges: &[Range], n: Option<usize>) -> bool {
    n.is_some_and(|n| ranges.iter().any(|[a, b]| (*a..=*b).contains(&n)))
}

impl Comparison<'_> {
    fn validate(&self, op: &mut Operation<'_>, target: &mut Target) -> Result<bool> {
        target.path = self.canonical(&target.path).into();
        let (a, b) = self.entries(&target.path);
        if a.is_none() && b.is_none() {
            return Ok(false);
        }
        if target.whole() {
            return Ok(true);
        }
        let file = self.render(op, &target.path)?;
        let before = file.rows.iter().filter_map(|r| r.base).max().unwrap_or(0);
        let after = file.rows.iter().filter_map(|r| r.head).max().unwrap_or(0);
        Ok(target.lines.iter().all(|[_, end]| *end <= after)
            && target.base_lines.iter().all(|[_, end]| *end <= before))
    }

    // Compare what was read, independent of line numbers or surrounding
    // context. Whole changed files follow the patch, context follows text.
    fn content(&self, op: &mut Operation<'_>, target: &Target) -> Result<String> {
        if target.missing {
            return Ok("missing".into());
        }
        let path = &target.path;
        let (a, b) = self.entries(path);
        let full = || serde_json::to_string(&(a, b));
        if target.whole() && !self.changes.contains_key(path) {
            return Ok(serde_json::to_string(&b)?);
        }
        let file = self.render(op, path)?;
        if file.notices.iter().any(|n| {
            matches!(
                n,
                Notice::Binary | Notice::Large | Notice::Submodule | Notice::InvalidUtf8
            )
        }) {
            return Ok(full()?);
        }
        let mut selected = Vec::new();
        let mut i = 0;
        while i < file.rows.len() {
            let row = &file.rows[i];
            if row.base.is_some() && row.head.is_some() || self.base.is_none() {
                if !target.whole() && target.selects(row) {
                    selected.push((' ', &row.text, &row.ending));
                }
                i += 1;
                continue;
            }
            let start = i;
            while i < file.rows.len()
                && (file.rows[i].head.is_none() || file.rows[i].base.is_none())
            {
                i += 1;
            }
            let block = &file.rows[start..i];
            let head = block.iter().any(|r| contains(&target.lines, r.head));
            let base = block.iter().any(|r| contains(&target.base_lines, r.base));
            for r in block {
                // Include the removed half of a replacement even if a range
                // only names the added line (and conversely).
                if target.selects(r) || (head && r.head.is_none()) || (base && r.base.is_none()) {
                    selected.push((if r.head.is_none() { '-' } else { '+' }, &r.text, &r.ending));
                }
            }
        }
        if target.whole() && selected.is_empty() {
            return Ok(full()?);
        }
        let modes = target.whole().then(|| {
            (
                a.map(|e| e.mode),
                b.map(|e| e.mode),
                self.changes.get(path).map(|c| c.status),
            )
        });
        hash(
            &serde_json::to_vec(&(modes, selected))?,
            gix_hash::Kind::Sha256,
        )
    }

    fn coverage(
        &self,
        op: &mut Operation<'_>,
        targets: &[(String, Target)],
        result: &mut ItemChanges,
    ) -> Result<()> {
        for (side, shot) in [("head", Some(self.at)), ("base", self.base)] {
            if let Some(shot) = shot
                && shot.omitted_count > 0
            {
                result.warnings.push(json!({"code":"paths_omitted","side":side,"count":shot.omitted_count,"paths":shot.omitted}));
            }
        }
        if self.base.is_none() {
            return Ok(());
        }
        let mut by_path = BTreeMap::<_, Vec<_>>::new();
        for (id, target) in targets {
            if !target.missing {
                by_path.entry(&target.path).or_default().push((id, target));
            }
        }
        let mut paths = BTreeSet::new();
        for (path, items) in &by_path {
            op.check()?;
            let whole = items.iter().any(|(_, t)| t.whole());
            if items.iter().all(|(_, t)| t.whole()) {
                continue;
            }
            let mut added = BTreeSet::new();
            let mut removed = BTreeSet::new();
            if self.changes.contains_key(*path) {
                let file = self.render(op, path)?;
                for row in file.rows {
                    match (row.base, row.head) {
                        (None, Some(n)) => {
                            added.insert(n);
                        }
                        (Some(n), None) => {
                            removed.insert(n);
                        }
                        _ => {}
                    }
                }
            }
            let mut remaining_head = added.clone();
            let mut remaining_base = removed.clone();
            for (id, t) in items {
                for (field, ranges, changed, remaining) in [
                    ("lines", &t.lines, &added, &mut remaining_head),
                    ("base_lines", &t.base_lines, &removed, &mut remaining_base),
                ] {
                    for range @ [start, end] in ranges {
                        op.check()?;
                        if changed.range(*start..=*end).next().is_none() {
                            result
                                .warnings
                                .push(json!({"code":"range_outside_change","item":id,field:range}));
                        }
                        while let Some(&line) = remaining.range(*start..=*end).next() {
                            remaining.remove(&line);
                        }
                    }
                }
            }
            if !whole && let Some(change) = self.changes.get(*path) {
                let (a, b) = self.entries(path);
                let metadata = change.status == Status::Renamed
                    || matches!((a,b),(Some(a),Some(b)) if a.mode!=b.mode);
                if metadata
                    || added.is_empty() && removed.is_empty()
                    || !remaining_base.is_empty()
                    || !remaining_head.is_empty()
                {
                    paths.insert(*path);
                }
            }
        }
        paths.extend(self.changes.keys().filter(|p| !by_path.contains_key(*p)));
        if !paths.is_empty() {
            result
                .warnings
                .push(json!({"code":"unlisted_changes","paths":paths}));
        }
        Ok(())
    }
}

// A revision has two independent timelines. Move head ranges between
// heads and removed-code ranges between bases, never across the review diff.
struct Mapping<'a> {
    head: Comparison<'a>,
    base: Option<Comparison<'a>>,
}
impl<'a> Mapping<'a> {
    fn new<'r: 'a>(
        op: &mut Operation<'r>,
        old: &Comparison<'a>,
        new: &Comparison<'a>,
    ) -> Result<Self> {
        Ok(Self {
            head: Comparison::build(op, new.at, Some(old.at))?,
            base: old
                .base
                .zip(new.base)
                .map(|(a, b)| Comparison::build(op, b, Some(a)))
                .transpose()?,
        })
    }
    fn map(&self, op: &mut Operation<'_>, target: &mut Target) -> Result<()> {
        let original = target.path.clone();
        target.path = self.head.canonical(&original).into();
        if !target.lines.is_empty() {
            target.missing = !move_lines(op, &self.head, &original, &mut target.lines)?;
        }
        if !target.base_lines.is_empty() {
            let Some(base) = &self.base else {
                target.missing = true;
                return Ok(());
            };
            if target.lines.is_empty() {
                target.path = base.canonical(&original).into();
            }
            target.missing |= !move_lines(op, base, &original, &mut target.base_lines)?;
        }
        Ok(())
    }
}
fn move_lines(
    op: &mut Operation<'_>,
    view: &Comparison<'_>,
    path: &str,
    ranges: &mut [Range],
) -> Result<bool> {
    let (before, after) = view.entries(path);
    if before.is_none() || after.is_none() {
        return Ok(false);
    }
    if before == after {
        return Ok(true);
    }
    let file = view.render(op, path)?;
    let mut map = BTreeMap::new();
    for row in file.split() {
        if let (Some(old), Some(new)) = (
            row.left.and_then(|r| r.base),
            row.right.and_then(|r| r.head),
        ) {
            map.insert(old, new);
        }
    }
    for [a, b] in ranges {
        let (Some(start), Some(end)) = (map.get(a), map.get(b)) else {
            return Ok(false);
        };
        *a = *start;
        *b = *end;
    }
    Ok(true)
}

impl Operation<'_> {
    fn subject(
        &mut self,
        revision: Option<&Revision>,
        paths: &BTreeSet<String>,
    ) -> Result<(Snapshot, Option<Snapshot>)> {
        if let Some(r) = revision {
            self.snapshots(r)
        } else {
            Ok((self.standalone(paths)?, None))
        }
    }
    pub(super) fn items(
        &mut self,
        revision: Option<&Revision>,
        source: ItemSource<'_>,
        items: &mut [Item],
        symbols: Option<&dyn SymbolResolver>,
    ) -> Result<ItemChanges> {
        ensure!(items.len() <= MAX_FILES, "too many reading list items");
        let mut targets = vec![];
        let mut range_count = 0;
        // Read only named files. Batch pack access across the list.
        for item in items.iter() {
            self.check()?;
            let target = Target::parse(&item.target)?;
            range_count += target.lines.len() + target.base_lines.len();
            ensure!(range_count <= MAX_FILES, "too many reading list ranges");
            targets.push((item.id.clone(), target));
        }
        let names = targets.iter().map(|(_, t)| t.path.clone()).collect();
        let (head, base) = self.subject(revision, &names)?;
        let view = Comparison::build(self, &head, base.as_ref())?;
        let previous = match source {
            ItemSource::Inherited(r) | ItemSource::Replacement(r) => Some(r),
            _ => None,
        };
        let existing = match source {
            ItemSource::Addition(existing) | ItemSource::Amendment(existing) => existing,
            _ => previous.map_or(&[][..], |r| &r.items),
        };
        let prior: BTreeMap<_, _> = existing.iter().map(|i| (&i.id, i)).collect();
        let old = previous
            .filter(|_| !items.is_empty())
            .map(|r| history(self.snapshots(r)))
            .transpose()?
            .flatten();
        let old = old
            .as_ref()
            .map(|(h, b)| history(Comparison::build(self, h, b.as_ref())))
            .transpose()?
            .flatten();
        let amendment = matches!(source, ItemSource::Amendment(_));
        let inherited = matches!(source, ItemSource::Inherited(_));
        let mapping = old
            .as_ref()
            .filter(|_| inherited)
            .map(|old| history(Mapping::new(self, old, &view)))
            .transpose()?
            .flatten();
        let mut used: BTreeSet<_> = items.iter().chain(existing).map(|i| i.id.clone()).collect();
        let mut next = 1;
        let mut result = ItemChanges::default();
        let paths: Vec<_> = targets
            .iter()
            .filter(|(_, t)| t.symbol.is_some() || !t.whole() || previous.is_some())
            .map(|(_, t)| t.path.as_str())
            .collect();
        self.load(&head, paths.iter().filter_map(|p| view.entries(p).1))?;
        if let Some(base) = &base {
            self.load(base, paths.iter().filter_map(|p| view.entries(p).0))?;
        }
        for (item, (id, t)) in items.iter_mut().zip(&mut targets) {
            self.check()?;
            if id.is_empty() {
                loop {
                    *id = format!("it_{next}");
                    next += 1;
                    if used.insert(id.clone()) {
                        break;
                    }
                }
                item.id.clone_from(id);
            }
            if let Some(symbol) = t.symbol.take() {
                ensure!(
                    t.whole() && !symbol.trim().is_empty(),
                    "give either a symbol or ranges"
                );
                let entry = view.entries(&t.path).1.context("missing symbol path")?;
                let bytes = self
                    .blobs
                    .get(&entry.id)
                    .context("symbol source unavailable")?;
                let resolver = symbols.context("symbol index unavailable; supply lines")?;
                let [start, end] =
                    resolver.resolve(view.canonical(&t.path), bytes, &symbol, self.deadline)?;
                ensure!(start > 0 && start <= end, "invalid symbol range");
                t.lines.push([start, end]);
            }
            let prior = prior.get(id);
            let before = prior.map(|p| Target::parse(&p.target)).transpose()?;
            let mapped_owner = (amendment || previous.is_some())
                && prior.is_some_and(|p| matches!(p.added_by, Some(core::Author::Human { .. })));
            let echoed_missing = before.as_ref().filter(|old| {
                old.missing
                    && old.lines == t.lines
                    && old.base_lines == t.base_lines
                    && (old.path == t.path || amendment && old.path == view.canonical(&t.path))
            });
            if !inherited && !mapped_owner {
                // Trust only the stored target. Its line numbers may now be
                // valid for unrelated text, even under a rename alias.
                if amendment && let Some(old) = echoed_missing {
                    t.clone_from(old);
                } else {
                    t.missing = false;
                }
            }
            if inherited && !t.missing {
                if let Some(mapping) = &mapping {
                    let mut mapped = t.clone();
                    if history(mapping.map(self, &mut mapped))?.is_some() {
                        *t = mapped;
                    } else {
                        t.missing = true;
                    }
                } else if !t.whole() {
                    t.missing = true;
                }
            }
            if !t.missing && !view.validate(self, t)? {
                ensure!(
                    inherited || echoed_missing.is_some(),
                    "unknown file or range outside {}",
                    t.path
                );
                t.missing = true;
            }
            if previous.is_some()
                && let Some(before) = &before
                && (t.missing
                    || view.entries(&t.path).1.is_some_and(Entry::unavailable)
                    || match &old {
                        Some(old) => {
                            history(old.content(self, before))? != Some(view.content(self, t)?)
                        }
                        None => true,
                    })
            {
                result.changed.insert(id.clone());
            }
            item.target = serde_json::to_value(t)?;
            if amendment && prior.is_some_and(|p| p.target != item.target) {
                result.changed.insert(id.clone());
            }
        }
        if !matches!(source, ItemSource::Addition(_)) {
            view.coverage(self, &targets, &mut result)?;
        }
        self.check()?;
        Ok(result)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Location {
    path: String,
    #[serde(default)]
    side: Option<String>,
    #[serde(default)]
    lines: Option<Range>,
    #[serde(default)]
    columns: Option<Range>,
    #[serde(skip)]
    through_newline: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Point {
    line: usize,
    column: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    side: String,
    start: Point,
    end: Point,
    whole: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selected {
    path: String,
    selection: Selection,
}

impl Location {
    // Viewer selections end at an exclusive caret. A caret at the start
    // of the next line includes the preceding line ending, even for CRLF.
    fn request(data: Value) -> Result<Self> {
        let Some(selection) = data.get("selection") else {
            return Ok(serde_json::from_value(data)?);
        };
        ensure!(
            selection["start"].is_object() && selection["end"].is_object(),
            "expected a viewer selection"
        );
        let Selected { path, selection } = serde_json::from_value(data)?;
        let Selection {
            side,
            start,
            end,
            whole,
        } = selection;
        ensure!(
            start.column > 0 && end.column > 0 && end.line > 0,
            "invalid selection"
        );
        if whole {
            ensure!(
                start.column == 1 && end.column == 1,
                "whole lines start at column one"
            );
        }
        let through_newline = !whole && end.column == 1;
        Ok(Self {
            path,
            side: Some(side),
            lines: Some([start.line, end.line - usize::from(through_newline)]),
            columns: (!whole).then_some([start.column, end.column - 1]),
            through_newline,
        })
    }

    fn target(&self) -> Result<Target> {
        let mut target = Target {
            path: self.path.clone(),
            ..Default::default()
        };
        path_ok(&self.path)?;
        let ranges = match self.side.as_deref().unwrap_or("head") {
            "head" => &mut target.lines,
            "base" => &mut target.base_lines,
            _ => anyhow::bail!("unknown anchor side"),
        };
        if let Some([a, b]) = self.lines {
            ensure!(a > 0 && a <= b, "invalid anchor range");
            ranges.push([a, b]);
        }
        Ok(target)
    }
}

impl Operation<'_> {
    pub(super) fn anchor(&mut self, revision: Option<&Revision>, data: Value) -> Result<Anchor> {
        if data.is_null() {
            return Ok(Anchor {
                summary: "Review".into(),
                quote: None,
                data,
            });
        }
        let loc = Location::request(data)?;
        let (head, base) = self.subject(revision, &BTreeSet::from([loc.target()?.path]))?;
        let view = Comparison::build(self, &head, base.as_ref())?;
        let exploration = revision.and_then(|r| r.payload.get("exploration_id"));
        self.quote(&view, loc, exploration)
    }
    fn quote(
        &mut self,
        view: &Comparison<'_>,
        mut loc: Location,
        exploration: Option<&Value>,
    ) -> Result<Anchor> {
        let mut target = loc.target()?;
        ensure!(
            view.validate(self, &mut target)?,
            "unknown anchor path or range"
        );
        let (a, b) = view.entries(&target.path);
        let base = loc.side.as_deref() == Some("base");
        let entry = (if base { a } else { b }).context("missing anchor side")?;
        loc.path.clone_from(&target.path);
        let mut summary = loc.path.clone();
        let quote = if let Some([a, b]) = loc.lines {
            summary.push_str(&format!(":{a}-{b}"));
            let file = view.render(self, &loc.path)?;
            if loc.through_newline
                && let Some([_, end]) = &mut loc.columns
            {
                let last = file
                    .rows
                    .iter()
                    .find(|row| (if base { row.base } else { row.head }) == Some(b))
                    .context("missing selection end")?;
                *end = last.text.chars().count() + 1;
            }
            let mut text = String::new();
            for row in file.rows.iter().filter(|r| target.selects(r)) {
                let n = if base { row.base } else { row.head };
                let mut from = 0;
                let mut to = row.text.len();
                let mut ending = n != Some(b);
                if let Some([start, end]) = loc.columns {
                    ensure!(
                        start > 0 && end > 0 && (a != b || start <= end),
                        "invalid anchor columns"
                    );
                    // The boundary after the text names the line ending as a
                    // unit, so even a selection of just CRLF is representable.
                    let boundary = |column: usize| {
                        row.text
                            .char_indices()
                            .map(|(i, _)| i)
                            .chain(std::iter::once(row.text.len()))
                            .nth(column - 1)
                            .context("column outside line")
                    };
                    if n == Some(a) {
                        from = boundary(start)?;
                    }
                    if n == Some(b) {
                        let offset = boundary(end)?;
                        if let Some(ch) = row.text[offset..].chars().next() {
                            to = offset + ch.len_utf8();
                        } else {
                            ensure!(!row.ending.is_empty(), "column outside line");
                            ending = true;
                        }
                    }
                }
                text.push_str(&row.text[from..to]);
                if ending {
                    text.push_str(&row.ending);
                }
                ensure!(text.len() <= 65536, "anchor quote too large");
            }
            Some(text)
        } else {
            ensure!(loc.columns.is_none(), "columns require lines");
            None
        };
        let mut data = serde_json::to_value(loc)?;
        if let Some(id) = exploration {
            data["content_id"] = json!(entry.id);
            data["exploration_id"] = id.clone();
        }
        Ok(Anchor {
            summary,
            quote,
            data,
        })
    }
    pub(super) fn remap(
        &mut self,
        from: &Revision,
        to: &Revision,
        anchor: &Anchor,
    ) -> Result<Option<Anchor>> {
        if anchor.data.is_null() {
            return Ok(Some(anchor.clone()));
        }
        let mut loc: Location = serde_json::from_value(anchor.data.clone())?;
        let (a, b) = self.snapshots(from)?;
        let (c, d) = self.snapshots(to)?;
        let old = Comparison::build(self, &a, b.as_ref())?;
        let new = Comparison::build(self, &c, d.as_ref())?;
        let mut target = loc.target()?;
        Mapping::new(self, &old, &new)?.map(self, &mut target)?;
        if target.missing || !new.validate(self, &mut target)? {
            return Ok(None);
        }
        let (before, after) = new.entries(&target.path);
        if (if loc.side.as_deref() == Some("base") {
            before
        } else {
            after
        })
        .is_none()
        {
            return Ok(None);
        }
        loc.path = target.path;
        loc.lines = target.lines.first().or(target.base_lines.first()).copied();
        if let (Some([start, end]), Some([first, last])) = (loc.columns, loc.lines) {
            let file = new.render(self, &loc.path)?;
            let base = loc.side.as_deref() == Some("base");
            for row in file.rows {
                let n = if base { row.base } else { row.head };
                let limit = row.text.chars().count() + usize::from(!row.ending.is_empty());
                if n == Some(first) && start > limit || n == Some(last) && end > limit {
                    return Ok(None);
                }
            }
        }
        let current = self.quote(&new, loc, None)?;
        // Earlier versions normalized internal separators to LF.
        Ok((anchor.quote == current.quote
            || current
                .quote
                .as_ref()
                .is_some_and(|q| anchor.quote.as_ref() == Some(&q.replace("\r\n", "\n"))))
        .then_some(current))
    }
}

#[test]
fn history_propagates_timeouts_and_corruption() {
    for message in [
        "git timed out",
        "corrupt stored blob",
        "corrupt snapshot manifest",
    ] {
        assert_eq!(
            history::<()>(Err(anyhow::anyhow!(message)))
                .unwrap_err()
                .to_string(),
            message
        );
    }
}
