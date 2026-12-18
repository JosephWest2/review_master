//! Match literal Rust source paths against saved names only.
use super::*;
use rvw_intelligence::navigation::{RustIncludes, RustModulePath};

pub(super) const PATH_BYTES: usize = 16 << 20;

#[derive(Default)]
pub(super) struct Sources<'a> {
    pub(super) has_rust: bool,
    pub(super) links: Vec<&'a str>,
    pub(super) callers: Vec<&'a str>,
    pub(super) automatic: Vec<(&'a str, &'a str)>,
}

enum Saved<'a> {
    File(&'a str, &'a str),
    Directory,
}

// For a file symlink rustc resolves the next include relative to the
// spelling at the call site. The saved blob can be in another directory.
// Directory links, including a link before "..", change that directory.
fn source<'a>(
    snapshot: &'a Snapshot,
    links: &HashMap<&str, String>,
    path: &mut String,
    literal: &str,
    budget: &mut usize,
    linked: &mut bool,
) -> Option<Saved<'a>> {
    *budget = budget.saturating_sub(path.len() + literal.len());
    if *budget == 0 || literal.starts_with('/') || literal.len() > 4096 {
        return None;
    }
    let mut remaining: Vec<_> = literal.split('/').rev().collect();
    let mut name = None;
    let mut hops = 0;
    while let Some(part) = remaining.pop() {
        match part {
            "" | "." => continue,
            ".." if path.is_empty() => return None,
            ".." => path.truncate(path.rfind('/').unwrap_or(0)),
            component => {
                let base = path.len();
                if base > 0 {
                    path.push('/');
                }
                path.push_str(component);
                if path.len() > 4096 {
                    return None;
                }
                let Some((saved, entry)) = snapshot.files().get_key_value(path.as_str()) else {
                    continue;
                };
                if remaining.is_empty() {
                    name.get_or_insert(saved.as_str());
                }
                *linked |= linked_directory(entry.mode);
                if entry.mode == 0o120000 {
                    let Some(target) = links.get(saved.as_str()) else {
                        // This lookup needs the unread link. Its destination
                        // could be in any package on the side.
                        *budget = 0;
                        return None;
                    };
                    hops += 1;
                    *budget = budget.saturating_sub(target.len());
                    if *budget == 0 || hops > 40 || target.starts_with('/') {
                        return None;
                    }
                    path.truncate(base);
                    remaining.extend(target.split('/').rev());
                } else if matches!(entry.mode, 0o100644 | 0o100755) && remaining.is_empty() {
                    return Some(Saved::File(name?, saved));
                } else {
                    return None;
                }
            }
        }
    }
    Some(Saved::Directory)
}

// Apply the same target rules at the link as at an ordinary directory.
// Only a possible target directory can lead to another scan, so the
// depth is bounded by the target layout, even for a link back to a parent.
fn linked_targets<'a>(
    snapshot: &'a Snapshot,
    links: &HashMap<&str, String>,
    owner: &'a str,
    link: &str,
    budget: &mut usize,
    targets: &mut Vec<(&'a str, String)>,
) -> bool {
    let mut dir = owner.to_owned();
    match source(snapshot, links, &mut dir, link, budget, &mut false) {
        Some(Saved::File(..)) => return true, // File links are checked separately.
        None => return false,
        Some(Saved::Directory) => {}
    }
    if !dir.is_empty() {
        dir.push('/');
    }
    let start = targets.len();
    let mut complete = true;
    for (path, entry) in snapshot.files().range(dir.clone()..) {
        let Some(child) = path.strip_prefix(&dir) else {
            break;
        };
        *budget = budget.saturating_sub(link.len() + 1 + child.len());
        if *budget == 0 {
            return false;
        }
        let alias = format!("{link}/{child}");
        if linked_directory(entry.mode) && automatic_target(&alias, true) {
            complete &= linked_targets(snapshot, links, owner, &alias, budget, targets);
        }
        if automatic_target(&alias, false) {
            targets.push((owner, alias));
        }
    }
    complete && targets.len() > start
}

#[derive(Clone, Copy)]
struct Missing<'a> {
    owner: &'a str,
    linked: bool,
}

// A crate root foo.rs looks beside itself. When selected by `mod foo;`
// the same source can instead use foo/. A target, an include and a module
// can all select the same saved name. Decide after seeing all of them.
#[derive(Clone, Copy, PartialEq)]
enum Directory {
    Either,
    Beside,
    Below,
}

#[derive(Clone, Copy, PartialEq)]
enum Selection {
    Include,
    Module {
        directory: Directory,
        fallback: bool,
    },
}

impl Selection {
    fn possible(self, known: Option<&Directory>, linked: bool) -> bool {
        let Self::Module {
            directory,
            fallback,
        } = self
        else {
            return true;
        };
        let Some(&known) = known else {
            // A detached source can simply have no module beside it.
            return fallback || linked;
        };
        directory == Directory::Either || known == Directory::Either || directory == known
    }
}

struct MissingSite<'a> {
    name: &'a str,
    site: (&'a str, usize),
    target: Missing<'a>,
    kind: Selection,
}

// How files are selected on this side is separate from which lexical
// bindings they share. A module edge carries only the crate's prelude.
#[derive(Default)]
struct Ownership<'a> {
    selected: HashMap<&'a str, Directory>,
    edges: Vec<(&'a str, &'a str)>,
    missing: Vec<MissingSite<'a>>,
    linked_sites: HashSet<(&'a str, usize)>,
}

// Find every possible caller of a hidden source, including on cycles.
fn reachable<'a>(
    mut seen: HashSet<&'a str>,
    edges: impl Iterator<Item = (&'a str, &'a str)>,
) -> HashSet<&'a str> {
    if !seen.is_empty() {
        let mut children = HashMap::<_, Vec<_>>::new();
        for (from, to) in edges {
            children.entry(from).or_default().push(to);
        }
        let mut pending = Vec::from_iter(seen.iter().copied());
        while let Some(path) = pending.pop() {
            for &child in children.get(path).into_iter().flatten() {
                if seen.insert(child) {
                    pending.push(child);
                }
            }
        }
    }
    seen
}

fn missing_owner<'a>(
    snapshot: &'a Snapshot,
    cargo: &CargoManifests<'a>,
    dir: &'a str,
    path: &str,
) -> &'a str {
    // A missing bridge can be in a different package. Retain
    // the last saved location, including any directory links.
    let parent = directory(path);
    if let Some(owner) = cargo.enclosing_package(parent) {
        return owner;
    }
    // Without a manifest keep the uncertainty beside the
    // absent file. An empty directory has no saved siblings.
    if parent.is_empty() {
        return "";
    }
    let prefix = format!("{parent}/");
    snapshot
        .files()
        .range(prefix.clone()..)
        .next()
        .filter(|(p, _)| p.starts_with(&prefix))
        .map_or_else(|| cargo.package(dir), |(p, _)| &p[..parent.len()])
}

impl<'a> Sources<'a> {
    fn link_texts(
        &self,
        reader: &Reader,
        snapshot: &Snapshot,
    ) -> anyhow::Result<Option<HashMap<&'a str, String>>> {
        let mut budget = reader.budgets().bytes.min(1 << 20);
        let mut links = Vec::new();
        for &path in &self.links {
            let entry = &snapshot.files()[path];
            if entry.mode != 0o120000 || entry.unavailable() || entry.size > 4096 {
                continue;
            }
            let Some(left) = budget.checked_sub(entry.size as usize + 100) else {
                return Ok(None);
            };
            budget = left;
            links.push(path);
        }
        let texts = reader.link_texts(snapshot, &links)?;
        Ok(Some(
            links
                .into_iter()
                .zip(texts)
                .filter_map(|(path, bytes)| {
                    Some((path, std::str::from_utf8(&bytes?).ok()?.to_owned()))
                })
                .collect(),
        ))
    }

    pub(super) fn collect(
        self,
        reader: &Reader,
        snapshot: &'a Snapshot,
        index: &RwLock<Index>,
        cargo: &CargoManifests<'a>,
        cancel: impl Fn() -> bool,
    ) -> anyhow::Result<RustIncludes<'a>> {
        let uncertain = || {
            // An uninspected source may itself include any saved module.
            index.write().unwrap().rust_source_gap(None);
            RustIncludes::uncertain_side()
        };
        let mut includes = RustIncludes::default();
        if !self.has_rust {
            return Ok(includes);
        }
        let Some(targets_by_link) = self.link_texts(reader, snapshot)? else {
            return Ok(uncertain());
        };
        let mut unseen = cargo.redirected();
        let mut pending: Vec<_> = self.callers.into_iter().map(|p| (p, p)).collect();
        let mut path_bytes = PATH_BYTES;
        let mut discovered = Vec::new();
        for &path in &self.links {
            for owner in target_owners(snapshot, path, true) {
                if !linked_targets(
                    snapshot,
                    &targets_by_link,
                    owner,
                    path[owner.len()..].trim_start_matches('/'),
                    &mut path_bytes,
                    &mut discovered,
                ) {
                    unseen.insert(owner);
                }
            }
        }
        #[derive(Clone, Copy)]
        enum Origin {
            // The prelude walk also inspects detached .rs links. Their
            // existence alone does not attach a file to another crate.
            Probe,
            Direct,
            FileAlias,
        }
        let mut redirects = HashSet::new();
        let mut unknown_link = false;
        let mut resolve = |dir: &'a str, literal: &str, origin: Origin| {
            let mut path = dir.to_owned();
            let mut linked = false;
            match source(
                snapshot,
                &targets_by_link,
                &mut path,
                literal,
                &mut path_bytes,
                &mut linked,
            ) {
                Some(Saved::File(name, saved)) => {
                    // Directory links can leave name == saved. Conversely a
                    // file link changes the base of the next relative include
                    // even when that include crosses no further links.
                    if matches!(origin, Origin::FileAlias)
                        || linked && matches!(origin, Origin::Direct)
                    {
                        redirects.insert(saved);
                    }
                    Ok((name, saved))
                }
                missing => {
                    // An absolute or unwalkable link has no reliable landing
                    // tree. Keep this separate from prelude evidence.
                    if missing.is_none() && linked && !matches!(origin, Origin::Probe) {
                        unknown_link = true;
                    }
                    Err(Missing {
                        owner: missing_owner(snapshot, cargo, dir, &path),
                        linked,
                    })
                }
            }
        };

        let mut targets = self.automatic;
        for (owner, dir, literal, origin) in self
            .links
            .iter()
            .copied()
            .filter(|p| Grammar::detect(p, "") == Some(Grammar::Rust))
            .flat_map(|p| {
                std::iter::once((cargo.package(directory(p)), "", p, Origin::Probe)).chain(
                    target_owners(snapshot, p, false)
                        .map(move |owner| (owner, "", p, Origin::Direct)),
                )
            })
            .chain(
                discovered
                    .iter()
                    .map(|(dir, p)| (*dir, *dir, p.as_str(), Origin::Direct)),
            )
        {
            match resolve(dir, literal, origin) {
                Ok(target) => {
                    targets.push((owner, target.0));
                    pending.push(target);
                }
                Err(other) => unseen.extend([owner, other.owner]),
            }
        }
        for (owner, paths) in &cargo.targets {
            // A missing flat file is harmless when Cargo can use the
            // directory layout. Check both against the saved link text too.
            let start = targets.len();
            let mut missing = Vec::new();
            for path in paths {
                match resolve(owner, path, Origin::Direct) {
                    Ok(target) => {
                        targets.push((*owner, target.0));
                        pending.push(target);
                    }
                    Err(other) => missing.push(other.owner),
                }
            }
            // Ambiguous matches can select a different, unseen main.rs
            // through Cargo's legacy fallback.
            if targets.len() - start != 1 {
                unseen.insert(*owner);
                unseen.extend(missing);
            }
        }

        // Extra files are evidence only. Never add a Rust parse of a
        // custom target to the cache for the grammar selected by its name.
        let mut skipped_rust = false;
        let mut extra = 4 << 20;
        let mut count = 0;
        let mut work = 1 << 17;
        let mut visited = HashSet::new();
        let mut ownership = Ownership::default();
        for &(_, name) in &targets {
            ownership.selected.insert(name, Directory::Beside);
        }
        while let Some((name, path)) = pending.pop() {
            if cancel() {
                break;
            }
            if !visited.insert(name) {
                continue;
            }
            let dir = directory(name);
            let owner = cargo.package(dir);
            let mut record = |symbols: &Symbols| {
                let cost = symbols.rust_include_cost();
                if cost > work {
                    work = 0;
                    pending.clear();
                    return;
                }
                work -= cost;
                let mut check = |site, absent: &[Missing<'a>], kind| {
                    let site = (path, site);
                    if name != path && absent.is_empty() {
                        ownership.linked_sites.insert(site);
                    }
                    for &target in absent {
                        ownership.missing.push(MissingSite {
                            name,
                            site,
                            target,
                            kind,
                        });
                    }
                };
                let unknown = Missing {
                    owner,
                    linked: false,
                };
                let required = Selection::Module {
                    directory: Directory::Either,
                    fallback: true,
                };
                let mut select = |target: (&'a str, &'a str), directory| {
                    let known = ownership.selected.entry(target.0).or_insert(directory);
                    if *known != directory {
                        *known = Directory::Either;
                    }
                    ownership.edges.push((name, target.0));
                    pending.push(target);
                };
                let stem = name.rsplit('/').next().and_then(|f| f.strip_suffix(".rs"));
                let usual = if matches!(stem, None | Some("main" | "lib" | "mod" | "build"))
                    || matches!(
                        dir.rsplit('/').next(),
                        Some("bin" | "tests" | "benches" | "examples")
                    ) {
                    Directory::Beside
                } else {
                    Directory::Below
                };
                let origin = if name == path {
                    Origin::Direct
                } else {
                    Origin::FileAlias
                };
                let mut resolve = |literal: &str| resolve(dir, literal, origin);
                let mut site = 0;
                for module in symbols.rust_module_paths() {
                    site += 1;
                    let (nested, p) = match module {
                        RustModulePath::Literal { nested, path }
                        | RustModulePath::Conventional { nested, path } => (*nested, path),
                        RustModulePath::Unknown => {
                            check(site, &[unknown], required);
                            continue;
                        }
                        RustModulePath::Truncated => {
                            work = 0;
                            pending.clear();
                            return;
                        }
                    };
                    if p.len() > 4096 {
                        check(site, &[unknown], required);
                        continue;
                    }
                    let child = stem.filter(|_| nested).map(|s| format!("{s}/{p}"));
                    let local = if child.is_some() {
                        Directory::Beside
                    } else {
                        Directory::Either
                    };
                    for (base, directory) in std::iter::once((&**p, local))
                        .chain(child.as_deref().map(|s| (s, Directory::Below)))
                    {
                        if matches!(module, RustModulePath::Conventional { .. }) {
                            let kind = Selection::Module {
                                directory,
                                fallback: false,
                            };
                            let file = resolve(&format!("{base}.rs"));
                            let folder = resolve(&format!("{base}/mod.rs"));
                            if let (Err(a), Err(b)) = (file, folder) {
                                check(site, &[a, b], kind);
                                continue;
                            }
                            check(site, &[], kind);
                            if let Ok(file) = file {
                                select(file, Directory::Below);
                            }
                            if let Ok(folder) = folder {
                                select(folder, Directory::Beside);
                            }
                        } else {
                            let target = resolve(base);
                            let kind = Selection::Module {
                                directory,
                                fallback: directory == Directory::Either || directory == usual,
                            };
                            check(site, target.err().as_slice(), kind);
                            if let Ok(target) = target {
                                select(target, Directory::Beside);
                            }
                        }
                    }
                }
                includes.record(name, path, symbols, |literal| {
                    site += 1;
                    let target = resolve(literal);
                    // A missing fragment can itself be the caller of
                    // another saved file, regardless of its suffix.
                    check(site, target.err().as_slice(), Selection::Include);
                    let target = target.ok()?;
                    select(target, Directory::Beside);
                    Some(target.0)
                });
            };
            if let Some(symbols) = index.read().unwrap().symbols(path)
                && symbols.grammar() == Grammar::Rust
            {
                record(symbols);
                continue;
            }
            let entry = &snapshot.files()[path];
            let size = entry.size;
            if !entry.unavailable() && count < 128 && size <= 1 << 20 && size <= extra {
                extra -= size;
                count += 1;
                if let Some(bytes) = reader.contents(snapshot, &[path])?.pop().flatten()
                    && let Ok(text) = std::str::from_utf8(&bytes)
                    && !text.contains('\0')
                    && let Ok(symbols) =
                        Grammar::Rust.symbols(text, Instant::now() + Duration::from_millis(500))
                {
                    index.write().unwrap().record_rust_redirects(name, &symbols);
                    record(&symbols);
                    continue;
                }
            }
            if Grammar::detect(path, "") == Some(Grammar::Rust) {
                // The main pass already checked these bytes for redirects.
                // Keep the prelude uncertain, but finish checking the other
                // fragments before deciding which methods are safe.
                skipped_rust = true;
                continue;
            }
            // Unlike an absent path, a saved source we could not inspect
            // can contain an arbitrary chain of includes across packages.
            return Ok(uncertain());
        }
        // Extra fragments can also contain macro definitions. Only now
        // do we know whether an otherwise detached link might be a module.
        let mut index = index.write().unwrap();
        if index.has_hidden_rust_module() {
            for link in self.links {
                let file = link.rsplit('/').next().unwrap();
                if snapshot.files()[link].mode != 0o120000
                    || file.contains('.') && !file.ends_with(".rs")
                {
                    continue;
                }
                let mut path = String::new();
                match source(
                    snapshot,
                    &targets_by_link,
                    &mut path,
                    link,
                    &mut path_bytes,
                    &mut false,
                ) {
                    Some(Saved::File(_, saved)) if file.ends_with(".rs") => {
                        redirects.insert(saved);
                    }
                    Some(Saved::Directory) if !file.contains('.') => {
                        index.redirect_rust_path(&path)
                    }
                    Some(_) => {}
                    None => {
                        unknown_link = true;
                        break;
                    }
                }
            }
        }
        if path_bytes == 0 || work == 0 {
            index.rust_source_gap(None);
            return Ok(RustIncludes::uncertain_side());
        }
        if unknown_link {
            index.rust_source_gap(None);
        } else {
            for path in redirects {
                index.redirect_rust_path(directory(path));
            }
        }
        drop(index);
        if skipped_rust {
            return Ok(RustIncludes::uncertain_side());
        }
        ownership.apply(cargo, targets, unseen, &mut includes);
        Ok(includes)
    }
}

impl<'a> Ownership<'a> {
    fn apply(
        self,
        cargo: &CargoManifests<'a>,
        targets: Vec<(&'a str, &'a str)>,
        mut unseen: HashSet<&'a str>,
        includes: &mut RustIncludes<'a>,
    ) {
        // A linked crate root need not compile at its storage location.
        // Check each literal against its saved spelling at the link.
        let mut callers = HashMap::new();
        let mut hidden = HashSet::new();
        for MissingSite {
            name,
            site,
            target,
            kind,
        } in self.missing
        {
            let known = self.selected.get(name);
            if !kind.possible(known, target.linked)
                || known.is_none() && name == site.0 && self.linked_sites.contains(&site)
            {
                continue;
            }
            let owner = cargo.package(directory(name));
            hidden.insert(name);
            if target.owner != owner {
                unseen.insert(target.owner);
            }
            if kind != Selection::Include
                || name != site.0
                || callers
                    .insert(owner, name)
                    .is_some_and(|other| other != name)
            {
                unseen.insert(owner);
            }
        }
        // An unseen caller might itself be shared by several crates.
        // Check all of its possible parents before applying the exception
        // for a single missing include with a known lexical scope.
        let hosts = reachable(hidden, self.edges.iter().map(|&(a, b)| (b, a)));
        for &path in &hosts {
            let owner = cargo.package(directory(path));
            if callers.get(owner) != Some(&path) {
                unseen.insert(owner);
            }
        }
        for &(owner, path) in &targets {
            if hosts.contains(path) && callers.get(owner) != Some(&path) {
                unseen.insert(owner);
            }
        }
        for (&owner, &caller) in &callers {
            includes.unseen_package(owner, Some(caller));
        }
        for &dir in &unseen {
            includes.unseen_package(dir, None);
        }
        includes.package_boundaries(cargo.packages.keys().copied());
        // Only selected sources inherit a second package's uncertainty.
        // Do not apply it to every neighbor below the nearer manifest.
        for (owner, name) in targets {
            if unseen.contains(owner) || callers.get(owner).is_some_and(|&p| p != name) {
                includes.uncertain_owner(name);
            }
        }
        for (from, to) in self.edges {
            if hosts.contains(from) {
                includes.uncertain_owner(to);
            }
            includes.selects(from, to);
        }
    }
}
