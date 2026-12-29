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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lines: Vec<Range>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    base_lines: Vec<Range>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    missing: bool,
    // In a repository's list, the ranges whose lines are not in this version, head ranges
    // first. They have their old numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    gone: Vec<usize>,
}
impl Target {
    fn parse(value: &Value) -> Result<Self> {
        let known = ["path", "lines", "base_lines", "missing", "gone"];
        let mut names = value.as_object().into_iter().flat_map(|t| t.keys());
        if let Some(name) = names.find(|name| !known.contains(&name.as_str())) {
            anyhow::bail!(
                "Unknown field {} in an item. An item takes path, note, lines, base_lines, section and id.",
                rvw_core::quoted(name)
            );
        }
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
            // Among moved ranges, the old numbers of those that are gone keep their place.
            if t.gone.is_empty() {
                ranges.sort_unstable();
                ranges.dedup();
            }
        }
        Ok(t)
    }
    fn whole(&self) -> bool {
        self.lines.is_empty() && self.base_lines.is_empty()
    }
    /// Which of the ranges hold this row, head ranges first.
    fn holding(&self, row: &Row) -> Vec<bool> {
        let holds = |n| move |range: &Range| contains(std::slice::from_ref(range), n);
        let head = self.lines.iter().map(holds(row.head));
        head.chain(self.base_lines.iter().map(holds(row.base)))
            .collect()
    }
    fn selects(&self, row: &Row) -> bool {
        self.whole() || contains(&self.lines, row.head) || contains(&self.base_lines, row.base)
    }
}
fn contains(ranges: &[Range], n: Option<usize>) -> bool {
    n.is_some_and(|n| ranges.iter().any(|[a, b]| (*a..=*b).contains(&n)))
}

impl Comparison<'_> {
    /// What is wrong with a target, if it is not in these files.
    fn refusal(&self, op: &mut Operation<'_>, target: &mut Target) -> Result<Option<String>> {
        target.path = self.canonical(&target.path).into();
        let path = &target.path;
        let (a, b) = self.entries(path);
        if a.is_none() && b.is_none() {
            let sides = if self.base.is_some() {
                "head or base"
            } else {
                "head"
            };
            return Ok(Some(format!("the file {path} is not in {sides}")));
        }
        if target.whole() {
            return Ok(None);
        }
        let file = self.read(op, &target.path)?;
        let before = file.rows.iter().filter_map(|r| r.base).max().unwrap_or(0);
        let after = file.rows.iter().filter_map(|r| r.head).max().unwrap_or(0);
        for (field, side, ranges, entry, count) in [
            ("lines", "head", &target.lines, b, after),
            ("base_lines", "base", &target.base_lines, a, before),
        ] {
            let Some([start, end]) = ranges.iter().find(|[_, end]| *end > count) else {
                continue;
            };
            let why = match &file.reason {
                _ if side == "base" && self.base.is_none() => "the submission has no base".into(),
                _ if entry.is_none() => format!("the file is not in {side}"),
                Some(reason) => format!("its lines cannot be read: {reason}"),
                None => format!("the file has {count} lines in {side}"),
            };
            return Ok(Some(format!("{field} {start}–{end} of {path}, but {why}")));
        }
        Ok(None)
    }

    // Compare what was read, independent of line numbers or surrounding
    // context. Whole changed files follow the patch, context follows text.
    // By range, the same text counts as different once another range holds it.
    fn content(&self, op: &mut Operation<'_>, target: &Target, by_range: bool) -> Result<String> {
        if target.missing {
            return Ok("missing".into());
        }
        let path = &target.path;
        let (a, b) = self.entries(path);
        let full = || serde_json::to_string(&(a, b));
        if target.whole() && !self.changes.contains_key(path) {
            return Ok(serde_json::to_string(&b)?);
        }
        let file = self.read(op, path)?;
        if file.notices.iter().any(|n| {
            matches!(
                n,
                Notice::Binary | Notice::Large | Notice::Submodule | Notice::InvalidUtf8
            )
        }) {
            return Ok(full()?);
        }
        let holding = |row| by_range.then(|| target.holding(row));
        let mut selected = Vec::new();
        let mut i = 0;
        while i < file.rows.len() {
            let row = &file.rows[i];
            if row.base.is_some() && row.head.is_some() || self.base.is_none() {
                if !target.whole() && target.selects(row) {
                    selected.push((' ', &row.text, &row.ending, holding(row)));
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
                    let mark = if r.head.is_none() { '-' } else { '+' };
                    selected.push((mark, &r.text, &r.ending, holding(r)));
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
            let Some(shot) = shot else { continue };
            if shot.omitted_count > 0 {
                result.warnings.push(json!({"code":"paths_omitted","side":side,"count":shot.omitted_count,"paths":shot.omitted}));
            }
            if !shot.uncertain.is_empty() {
                let paths: Vec<_> = shot.uncertain.iter().take(32).collect();
                result.warnings.push(json!({"code":"maybe_changed","side":side,"count":shot.uncertain.len(),"paths":paths}));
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
                let file = self.read(op, path)?;
                for row in &file.rows {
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
    // Whether a range can start or end at the line that replaced its own. A review says
    // that such an item changed.
    edited: bool,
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
            edited: true,
        })
    }
    fn map(&self, op: &mut Operation<'_>, target: &mut Target) -> Result<()> {
        let original = target.path.clone();
        target.path = self.head.canonical(&original).into();
        if !target.lines.is_empty() {
            target.missing =
                !move_lines(op, &self.head, &original, &mut target.lines, self.edited)?;
        }
        if !target.base_lines.is_empty() {
            let Some(base) = &self.base else {
                target.missing = true;
                return Ok(());
            };
            if target.lines.is_empty() {
                target.path = base.canonical(&original).into();
            }
            target.missing |=
                !move_lines(op, base, &original, &mut target.base_lines, self.edited)?;
        }
        Ok(())
    }
}
fn move_lines(
    op: &mut Operation<'_>,
    view: &Comparison<'_>,
    path: &str,
    ranges: &mut [Range],
    edited: bool,
) -> Result<bool> {
    let (before, after) = view.entries(path);
    if before.is_none() || after.is_none() {
        return Ok(false);
    }
    if before == after {
        return Ok(true);
    }
    let file = view.read(op, path)?;
    let ends: BTreeSet<_> = ranges.iter().flatten().copied().collect();
    let mut map = BTreeMap::new();
    for row in file.split() {
        if let (Some(old), Some(new)) = (
            row.left.and_then(|r| r.base),
            row.right.and_then(|r| r.head),
        ) && ends.contains(&old)
            && (edited || row.left.is_some_and(|r| r.head.is_some()))
        {
            map.insert(old, new);
        }
    }
    for [a, b] in ranges {
        let (Some(start), Some(end)) = (map.get(a), map.get(b)) else {
            return Ok(false);
        };
        let mut now = [*start, *end];
        if !edited {
            own_ends(&file.rows, [*a, *b], &mut now);
        }
        [*a, *b] = now;
    }
    Ok(true)
}

// The line that ends a function can be found again at the end of another one that was added
// below it, and the same goes for its first line and for some between them. So the range
// starts at the last line like its first one before what is left of it, and ends at the first
// one like its last after that. A last line at the margin that is there once, as at the end
// of a function, ends the range where it comes first, but not before another such line that is left.
fn own_ends(rows: &[Row], [a, b]: Range, [start, end]: &mut Range) {
    if a == b {
        return;
    }
    let text = |n| rows.iter().find(|r| r.base == Some(n)).map(|r| &r.text);
    let [first, last] = [text(a), text(b)];
    let old = rows.iter().filter(|r| r.base > Some(a) && r.base < Some(b));
    let margin = |t: &String| !t.is_empty() && !t.starts_with([' ', '\t']);
    let whole = last.is_some_and(margin) && !old.clone().any(|r| Some(&r.text) == last);
    let kept: Vec<_> = old.clone().filter_map(|r| r.head).collect();
    let like = |text, from, to| {
        let new = rows.iter().filter(move |r| Some(&r.text) == text);
        new.filter_map(|r| r.head)
            .filter(move |n| (from..to).contains(n))
    };
    let headers: BTreeSet<_> = old.map(|r| &r.text).filter(|t| margin(t)).collect();
    let header = rows.iter().filter(|r| headers.contains(&r.text));
    let header = header.filter_map(|r| r.head).filter(|n| n < end);
    let header = header.max().unwrap_or(0);
    let before = *kept.first().unwrap_or(end);
    *start = like(first, *start, before).next_back().unwrap_or(*start);
    let after = if whole && like(last, *start, header).next().is_none() {
        start
    } else {
        kept.last().unwrap_or(start)
    };
    *end = like(last, after + 1, *end).next().unwrap_or(*end);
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
    ) -> Result<ItemChanges> {
        ensure!(items.len() <= MAX_ITEMS, "too many reading list items");
        let mut targets = vec![];
        let mut range_count = 0;
        // Read only named files. Batch pack access across the list.
        for item in items.iter() {
            self.check()?;
            let target = Target::parse(&item.target)?;
            range_count += target.lines.len() + target.base_lines.len();
            ensure!(range_count <= MAX_ITEMS, "too many reading list ranges");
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
            .filter(|(_, t)| !t.whole() || previous.is_some())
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
            let prior = prior.get(id);
            let before = prior.map(|p| Target::parse(&p.target)).transpose()?;
            let mapped_owner = (amendment || previous.is_some())
                && prior.is_some_and(|p| matches!(p.added_by, Some(core::Author::Human { .. })));
            let echoed_missing = before.as_ref().filter(|old| {
                (old.missing || !old.gone.is_empty() && old.gone == t.gone)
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
                    t.gone.clear();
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
            if !t.missing
                && t.gone.is_empty()
                && let Some(refusal) = view.refusal(self, t)?
            {
                ensure!(
                    inherited || echoed_missing.is_some(),
                    "item {id}: {refusal}{}",
                    if head.uncertain.contains(&t.path) {
                        head.doubt()
                    } else {
                        String::new()
                    }
                );
                t.missing = true;
            }
            if previous.is_some()
                && let Some(before) = &before
            {
                let mut differs = |by_range| -> Result<bool> {
                    Ok(t.missing
                        || view.entries(&t.path).1.is_some_and(Entry::unavailable)
                        || head.uncertain.contains(&t.path)
                        || match &old {
                            Some(old) => {
                                history(old.content(self, before, by_range))?
                                    != Some(view.content(self, t, by_range)?)
                            }
                            None => true,
                        })
                };
                if differs(false)? {
                    result.changed.insert(id.clone());
                } else if t.lines.len() + t.base_lines.len() > 1 && differs(true)? {
                    result.ranges_changed.insert(id.clone());
                }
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

// The entries of a repository's list. Each has the version that its lines are from.
impl Operation<'_> {
    pub(super) fn origin(
        &mut self,
        snapshot: Option<&Revision>,
        items: &[Item],
    ) -> Result<Option<Value>> {
        if items.is_empty() {
            return Ok(None);
        }
        let paths = items.iter().map(|i| Target::parse(&i.target));
        let paths = paths.map(|t| t.map(|t| t.path)).collect::<Result<_>>()?;
        let side = |manifest: Option<&Value>| manifest.map(|m| json!({"manifest":m}));
        if let Some(Revision { payload, .. }) = snapshot {
            // Git can drop the commit that they are from.
            let mut shot = self.read(&payload["head"])?;
            shot.keep(&paths);
            self.preserve(shot)?;
            let [head, base] = ["head", "base"].map(|s| side(payload[s].get("manifest")));
            return Ok(Some(json!({"head":head,"base":base})));
        }
        // All names tell a renamed file from one that was there before. Without them, as
        // during a merge conflict, a file that goes is missing.
        let shot = match self.reader.operation().whole() {
            Ok(shot) if shot.omitted_count == 0 => {
                let mut listed = shot.clone();
                listed.keep(&paths);
                self.preserve(listed)?;
                shot
            }
            _ => {
                let shot = self.standalone(&paths)?;
                let mut shot = self.preserve(shot)?;
                shot.partial = true;
                shot
            }
        };
        let saved = self.save(&shot, "", None)?;
        Ok(Some(
            json!({"head":side(saved.get("manifest")),"base":null}),
        ))
    }

    fn whole(&mut self) -> Result<Snapshot> {
        match repository_at(&self.reader.root)? {
            Some(Repository::Bare) => Ok(self.head("HEAD")?.0),
            _ => self.worktree(),
        }
    }

    /// While something that the list needs cannot be read, as during a merge conflict or in a
    /// damaged store, its entries keep their lines. That is no proof that the code is gone.
    pub(super) fn follow(&mut self, to: Option<&Revision>, items: &mut [Item]) -> Result<()> {
        let (head, base) = if let Some(to) = to {
            self.snapshots(to)?
        } else {
            let listed = items.iter().filter(|i| i.origin.is_some());
            let paths = listed.filter_map(|i| i.target["path"].as_str().map(str::to_owned));
            let paths = paths.collect();
            let Ok(mut head) = found(self.standalone(&paths))? else {
                return Ok(());
            };
            // Only all files say where one that has gone from its path is now.
            if paths.iter().any(|p| !head.files.contains_key(p)) {
                let Ok(all) = found(self.whole())? else {
                    return Ok(());
                };
                if all.omitted_count == 0 {
                    head = all;
                }
            }
            (head, None)
        };
        let mut origins = BTreeMap::<String, Vec<&mut Item>>::new();
        for item in items {
            if let Some(origin) = &item.origin {
                origins.entry(origin.to_string()).or_default().push(item);
            }
        }
        let mut fault = None;
        for items in origins.into_values() {
            let from = Revision {
                payload: items[0].origin.clone().unwrap_or_default(),
                ..Default::default()
            };
            let (mut old, mut old_base) = match found(self.snapshots(&from))? {
                Ok(shots) => shots,
                Err(e) => {
                    fault = Some(e);
                    continue;
                }
            };
            let (mut new, mut new_base) = (head.clone(), base.clone());
            // Without a base the page says that old lines are not shown.
            let same_base = match (&old_base, &new_base) {
                (Some(a), Some(b)) => a.manifest.is_some() && a.manifest == b.manifest,
                _ => true,
            };
            let paths: BTreeSet<_> = items
                .iter()
                .filter_map(|i| i.target["path"].as_str().map(str::to_owned))
                .collect();
            for path in &paths {
                if let Some(entry) = old.files.get(path)
                    && self.reader.store.has(&entry.id)
                {
                    old.stored.insert(entry.id.clone());
                }
            }
            // Only a file that has gone from its path is looked for among those that are new.
            if old.partial || paths.iter().all(|p| new.files.contains_key(p)) {
                for shot in [&mut old, &mut new] {
                    shot.keep(&paths);
                }
                for shot in [&mut old_base, &mut new_base].into_iter().flatten() {
                    shot.keep(&paths);
                }
            }
            let from = Comparison::build(self, &old, old_base.as_ref())?;
            let at = Comparison::build(self, &new, new_base.as_ref())?;
            let mut mapping = Mapping::new(self, &from, &at)?;
            mapping.edited = false;
            for item in items {
                self.check()?;
                let target = Target::parse(&item.target)?;
                match found(self.followed(&mapping, target, same_base))? {
                    Ok(target) => {
                        item.target = serde_json::to_value(target)?;
                        item.origin = None;
                    }
                    Err(e) => fault = Some(e),
                }
            }
        }
        if let Some(e) = fault {
            let why =
                "Entries of a reading list keep their old lines, because their text cannot be read";
            command::unreadable(&e, why);
        }
        Ok(())
    }

    fn followed(
        &mut self,
        mapping: &Mapping<'_>,
        mut target: Target,
        same_base: bool,
    ) -> Result<Target> {
        let place = |path: &str| Target {
            path: path.into(),
            ..Default::default()
        };
        target.missing = false;
        let mut moved = place(&target.path);
        mapping.map(self, &mut moved)?;
        // One range can be gone without the others.
        let mut gone = vec![];
        let heads = target.lines.len();
        let bases = if same_base {
            0
        } else {
            target.base_lines.len()
        };
        for index in 0..heads + bases {
            let mut one = place(&target.path);
            let (ranges, range) = if index < heads {
                (&mut one.lines, &mut target.lines[index])
            } else {
                (&mut one.base_lines, &mut target.base_lines[index - heads])
            };
            ranges.push(*range);
            mapping.map(self, &mut one)?;
            match one.lines.first().or(one.base_lines.first()) {
                Some(now) if !one.missing => *range = *now,
                _ => gone.push(index),
            }
        }
        target.missing =
            heads + bases > 0 && gone.len() == target.lines.len() + target.base_lines.len();
        if !target.missing {
            target.path = moved.path;
            target.gone = gone;
        }
        Ok(target)
    }
}

// What could not be read, unless the whole operation stopped.
fn found<T>(result: Result<T>) -> Result<Result<T>> {
    let limits = [
        "repository byte limit exceeded",
        "blob read budget exceeded",
    ];
    match result {
        Err(e)
            if command::stopped(&e).is_some()
                || limits.contains(&e.root_cause().to_string().as_str()) =>
        {
            Err(e)
        }
        other => Ok(other),
    }
}

const MAX_QUOTE: usize = 64 * 1024;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Location {
    path: String,
    #[serde(default)]
    side: Option<String>,
    #[serde(default)]
    lines: Option<Range>,
    #[serde(default)]
    columns: Option<Range>,
    // A previous revision's head is displayed in the base pane. This
    // affects the source of a push, never the stored thread location.
    #[serde(default, skip_serializing)]
    previous: bool,
    #[serde(skip)]
    viewer_carets: bool,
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
            columns: (!whole).then_some([start.column, end.column]),
            previous: false,
            viewer_carets: !whole,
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

    // Use the same scalar positions the viewer displays, but retain the actual
    // selected bytes. Two different malformed sequences can both display as �.
    fn selected<'a>(&mut self, contents: &'a [u8]) -> Option<&'a [u8]> {
        let [first, last] = self.lines?;
        let mut lines = contents
            .split_inclusive(|b| *b == b'\n')
            .scan(0, |at, line| {
                let start = *at;
                *at += line.len();
                Some((start, line))
            });
        let (mut start, left) = lines.nth(first.checked_sub(1)?)?;
        let (end, right) = if first == last {
            (start, left)
        } else {
            lines.nth(last.checked_sub(first + 1)?)?
        };
        let text = crate::diff::strip(right);
        let Some([from, to]) = &mut self.columns else {
            return contents.get(start..end + text.len());
        };
        start += boundaries(crate::diff::strip(left)).nth(from.checked_sub(1)?)?;
        let mut offsets = boundaries(text);
        let after_ending = (text.len() != right.len()).then_some(right.len());
        let stop = if std::mem::take(&mut self.viewer_carets) {
            // Only the first caret of the following line includes the ending.
            // The last caret on this line is immediately before the ending.
            if *to == 1 {
                *to = offsets.count();
                after_ending?
            } else {
                *to = to.checked_sub(1)?;
                offsets.nth(*to)?
            }
        } else {
            // Explicit columns are inclusive. The column after the text
            // represents the whole ending, including both bytes of CRLF.
            offsets.nth(to.checked_sub(1)?)?;
            offsets.next().or(after_ending)?
        };
        (start < end + stop).then(|| &contents[start..end + stop])
    }

    fn anchor(self, quote: Option<String>) -> Result<Anchor> {
        let mut summary = self.path.clone();
        if let Some([a, b]) = self.lines {
            summary.push_str(&format!(":{a}-{b}"));
        }
        ensure!(
            quote.as_ref().is_none_or(|s| s.len() <= MAX_QUOTE),
            "anchor quote too large"
        );
        Ok(Anchor {
            summary,
            quote,
            source: None,
            data: serde_json::to_value(self)?,
        })
    }
}

// One boundary per displayed scalar plus the final caret. Each invalid
// chunk contributes a single replacement scalar, just as from_utf8_lossy does.
fn boundaries(text: &[u8]) -> impl Iterator<Item = usize> {
    let mut offset = 0;
    text.utf8_chunks()
        .flat_map(move |chunk| {
            let start = offset;
            let valid = chunk.valid();
            offset += valid.len() + chunk.invalid().len();
            valid
                .char_indices()
                .map(move |(i, _)| start + i)
                .chain((!chunk.invalid().is_empty()).then_some(start + valid.len()))
        })
        .chain(std::iter::once(text.len()))
}

impl Operation<'_> {
    pub(super) fn anchor(&mut self, revision: Option<&Revision>, data: Value) -> Result<Anchor> {
        if data.is_null() {
            return Ok(Anchor {
                summary: "Review".into(),
                quote: None,
                source: None,
                data,
            });
        }
        let mut loc = Location::request(data)?;
        let mut target = loc.target()?;
        let (head, base) = self.subject(revision, &BTreeSet::from([target.path.clone()]))?;
        let view = Comparison::build(self, &head, base.as_ref())?;
        ensure!(
            view.refusal(self, &mut target)?.is_none(),
            "unknown anchor path or range"
        );
        let (a, b) = view.entries(&target.path);
        let base = loc.side.as_deref() == Some("base");
        let entry = (if base { a } else { b }).context("missing anchor side")?;
        loc.path.clone_from(&target.path);
        let quote = if loc.lines.is_some() {
            let contents = self.blobs.get(&entry.id).context("missing anchor source")?;
            let bytes = loc.selected(contents).context("invalid anchor columns")?;
            ensure!(bytes.len() <= MAX_QUOTE, "anchor quote too large");
            Some(String::from_utf8_lossy(bytes).into_owned())
        } else {
            ensure!(loc.columns.is_none(), "columns require lines");
            None
        };
        let previous = loc.previous;
        let mut anchor = loc.anchor(quote)?;
        // Name the saved side the reader saw. A renamed file has
        // one display path, but a different source path on the base.
        let mut source = anchor.data.clone();
        let path = view.canonical(&target.path);
        let (snapshot, path, side) = if base {
            (
                view.base.context("missing base")?,
                view.base_path(path),
                "base",
            )
        } else {
            (view.at, path, if previous { "base" } else { "head" })
        };
        source["path"] = json!(path);
        source["side"] = json!(side);
        source["commit"] = json!(snapshot.commit());
        source["content_id"] = json!(entry.id);
        anchor.source = Some(source);
        if let Some(id) = revision.and_then(|r| r.payload.get("exploration_id")) {
            anchor.data["content_id"] = json!(entry.id);
            anchor.data["exploration_id"] = id.clone();
        }
        Ok(anchor)
    }

    pub(super) fn remap(
        &mut self,
        from: &Revision,
        to: &Revision,
        anchor: &Anchor,
        either_side: bool,
    ) -> Result<Option<Anchor>> {
        if anchor.data.is_null() {
            return Ok(Some(anchor.clone()));
        }
        let mut original: Location = serde_json::from_value(anchor.data.clone())?;
        let (a, b) = self.snapshots(from)?;
        let (c, d) = self.snapshots(to)?;
        let old = Comparison::build(self, &a, b.as_ref())?;
        let new = Comparison::build(self, &c, d.as_ref())?;

        // A renamed file has one display path but a different path in each
        // snapshot. Follow the source path across revisions before translating
        // back to the destination comparison's display path.
        let base = original.side.as_deref() == Some("base");
        let (source, path) = if base {
            let Some(source) = old.base else {
                return Ok(None);
            };
            (source, old.base_path(&original.path))
        } else {
            (old.at, old.canonical(&original.path))
        };
        let path = path.to_owned();
        let Some(entry) = source.files.get(&path) else {
            return Ok(None);
        };
        let original_blob = if original.lines.is_some() {
            self.load(source, Some(entry))?;
            self.blobs.get(&entry.id).cloned()
        } else {
            None
        };
        let bytes = original_blob
            .as_deref()
            .and_then(|blob| original.selected(blob));
        if original.lines.is_some() && bytes.is_none() {
            return Ok(None);
        }

        for on_base in std::iter::once(base).chain(either_side.then_some(!base)) {
            let destination = if on_base {
                let Some(side) = new.base else { continue };
                side
            } else {
                new.at
            };
            let timeline = Comparison::build(self, destination, Some(source))?;
            let mapped = timeline.canonical(&path);
            let Some(entry) = destination.files.get(mapped) else {
                continue;
            };
            let mut loc = original.clone();
            if let Some(lines) = &mut loc.lines
                && !move_lines(self, &timeline, &path, std::slice::from_mut(lines), true)?
            {
                continue;
            }
            loc.path = new.canonical(mapped).into();
            if on_base != base {
                loc.side = Some(if on_base { "base" } else { "head" }.into());
            }
            if let Some(selected) = bytes {
                if new.refusal(self, &mut loc.target()?)?.is_some() {
                    continue;
                }
                let current = self
                    .blobs
                    .get(&entry.id)
                    .and_then(|blob| loc.selected(blob));
                if current != Some(selected) {
                    continue;
                }
            }
            let quote = bytes.map(String::from_utf8_lossy);
            if quote.as_deref() != anchor.quote.as_deref() {
                // Old readers stored LF for internal separators. Both saved
                // selections must have matched byte for byte above. Keep the
                // old quote if restoring CRLF would put it over the limit.
                let (Some([a, b]), Some(text)) = (loc.lines, &quote) else {
                    return Ok(None);
                };
                if a == b || anchor.quote.as_ref() != Some(&text.replace("\r\n", "\n")) {
                    return Ok(None);
                }
                if text.len() > MAX_QUOTE {
                    return loc.anchor(anchor.quote.clone()).map(Some);
                }
            }
            return loc.anchor(quote.map(|s| s.into_owned())).map(Some);
        }
        Ok(None)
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

#[test]
fn a_limit_or_a_timeout_stops_a_list_and_a_fault_does_not() {
    for message in [
        "git timed out",
        "repository byte limit exceeded",
        "blob read budget exceeded",
    ] {
        assert!(found::<()>(Err(anyhow::anyhow!(message))).is_err());
    }
    assert!(found::<()>(Err(anyhow::anyhow!("corrupt stored blob"))).is_ok());
}
