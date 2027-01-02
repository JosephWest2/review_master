//! A key in a Go composite literal, looked up through the literal's type.
use super::*;

pub(super) enum Key<'a> {
    Fields(Vec<Hit<'a>>),
    /// A struct whose field the index does not know: an embedded field of
    /// the struct declared here, or a type the index does not see.
    Struct(Option<Hit<'a>>),
    /// A map, slice or array: the key is read as any other name.
    Value,
}

impl Index {
    /// `ty` is the literal's type as `T` or `pkg.T`, with one `[]` for each
    /// element literal between it and the key. Defined types and element
    /// types are followed through each type's hint. `at` is the key's byte
    /// in `f`, where a type declared in a function must be in scope.
    pub(super) fn go_key<'a>(
        &'a self,
        f: &'a File,
        at: u32,
        ty: &str,
        name: &str,
        hops: u8,
    ) -> Key<'a> {
        let base = ty.trim_end_matches("[]");
        let steps = (ty.len() - base.len()) / 2;
        // Another package's struct field is exported, so a lower-case key
        // in the literal of a type the index does not see is a map key, as
        // in `http.Header{key: v}`.
        let unseen = || match name.starts_with(char::is_uppercase) {
            true => Key::Struct(None),
            false => Key::Value,
        };
        let (t, dir) = match base.split_once('.') {
            Some((alias, t)) => {
                let renamed = self.go_renamed.get(alias);
                let spelled = self.spelled_unread(Grammar::Go, alias);
                let import =
                    (f.symbols.imports.iter()).find(|i| self.binds(f, i, alias, renamed, spelled));
                // One of several copies declares the struct. A field only one
                // of them has is no sure answer.
                if let Some(i) = import
                    && let gomod::Found::Copies(dirs) = &*self.go_import(&f.path, &i.module)
                {
                    let hits: Vec<_> = (self.go_declared(dirs, name))
                        .filter(|(_, d)| d.kind == Kind::Field && d.owner.as_deref() == Some(t))
                        .collect();
                    if steps == 0 && hits.len() > 1 {
                        return Key::Fields(hits);
                    }
                }
                match import.and_then(|i| self.go_path(&f.path, &i.module)) {
                    Some(dir) => (t, Some(dir)),
                    // A key of a C struct through cgo is a field.
                    None if import.is_some_and(|i| i.module == "C") => return Key::Struct(None),
                    None => return unseen(),
                }
            }
            None => (base, None),
        };
        let place = [dir.as_deref().unwrap_or_else(|| directory(&f.path))];
        let declares = |d: &Definition| d.kind == Kind::Type && d.owner.is_none();
        // A file that declares the type is built only with that one.
        let own = dir.is_none() && f.named(t).any(|d| declares(d) && !d.local);
        if !own {
            self.unsure_in_package(place[0], t);
        }
        let here = |o: &File| match own {
            true => std::ptr::eq(o, f),
            false => dir.is_some() || package(f, o),
        };
        let fields = || -> Vec<_> {
            (self.go_declared(&place, name))
                .filter(|(o, d)| d.kind == Kind::Field && d.owner.as_deref() == Some(t) && here(o))
                .collect()
        };
        let mut types = (self.go_declared(&place, t))
            .filter(|(o, d)| declares(d) && here(o))
            .peekable();
        if types.peek().is_none() {
            // A type declared in a function is local, and its fields, or
            // the type a local alias or defined type names, are all there
            // is to go by. The one in scope at the key comes first; another
            // is used only in a file whose parse error can cut a scope short.
            let broken = f.symbols.parse_error;
            let local =
                (f.named(t)).filter(|d| d.kind == Kind::Type && (broken || d.scope.contains(&at)));
            let near = |d: &&Definition| (!d.scope.contains(&at), d.scope.len());
            let hint = local.min_by_key(near).and_then(|d| d.hint.as_deref());
            let inner = hint.unwrap_or_default().trim_start_matches("[]");
            let depth = (hint.unwrap_or_default().len() - inner.len()) / 2;
            let head = inner.split(' ').next().unwrap_or_default();
            return match (dir.as_deref(), fields()) {
                (Some(_), _) => unseen(),
                // A key of a map, slice or array of the struct is a value.
                (None, _) if head == "struct" && depth != steps => Key::Value,
                (None, hits) if !hits.is_empty() => Key::Fields(hits),
                _ if depth <= steps && !matches!(head, "struct" | "") && hops < 8 => {
                    let next = inner.to_owned() + &"[]".repeat(steps - depth);
                    self.go_key(f, at, &next, name, hops + 1)
                }
                // An unread file of the package may declare it as a struct.
                _ if self.unsure_in_package(directory(&f.path), t) => Key::Struct(None),
                _ => Key::Value,
            };
        }
        // A struct declared under one build tag comes before a type another
        // tag defines over something else, and beside a field that one leads to
        // in another package.
        let mut next = None;
        let mut own = None;
        for (o, d) in types {
            // The fields owned by `t` are those of the struct at the end of
            // its hint, so a key matches them only at that struct's level.
            let hint = d.hint.as_deref().unwrap_or_default();
            let inner = hint.trim_start_matches("[]");
            let depth = (hint.len() - inner.len()) / 2;
            match inner.split(' ').next().unwrap_or_default() {
                "struct" if depth == steps => own = own.or(Some((o, d))),
                "struct" | "" => {}
                _ if depth <= steps => {
                    next = next.or(Some((o, inner.to_owned() + &"[]".repeat(steps - depth))));
                }
                _ => {}
            }
        }
        let (followed, unread) = unread::noting(|| match next {
            Some((o, next)) if hops < 8 => {
                let at = if std::ptr::eq(o, f) { at } else { u32::MAX };
                self.go_key(o, at, &next, name, hops + 1)
            }
            _ => Key::Value,
        });
        self.note(unread);
        let Some((o, d)) = own else {
            return followed;
        };
        let mut hits = fields();
        if let Key::Fields(more) = followed {
            let far = |h: &Hit<'a>| directory(&h.0.path) != directory(&o.path);
            hits.extend(more.into_iter().filter(far));
        }
        match hits.is_empty() {
            true => Key::Struct(Some((o, d))),
            false => Key::Fields(hits),
        }
    }

    /// The hits `candidates` gives in the files of `dirs`, in the same order.
    /// A common field such as `Name` is declared in thousands of others.
    pub(super) fn go_declared<'a>(
        &'a self,
        dirs: &[impl AsRef<str>],
        name: &str,
    ) -> impl Iterator<Item = Hit<'a>> {
        let files = dirs
            .iter()
            .filter_map(|d| self.go_directories.get(d.as_ref()));
        let mut files: Vec<_> = files.flatten().copied().collect();
        files.sort_unstable();
        files.dedup();
        let declaring = (self.definitions.get(&Grammar::Go)).and_then(|by_name| by_name.get(name));
        // Both are in order. A directory can also hold thousands of files.
        if let Some(ids) = declaring.filter(|ids| ids.len() < files.len()) {
            files = (ids.iter().copied())
                .filter(|id| files.binary_search(id).is_ok())
                .collect();
        }
        (files.into_iter().map(|id| &self.files[id]))
            .flat_map(move |o| o.named(name).filter(|d| !d.local).map(move |d| (o, d)))
    }

    /// Every field or type named `name`, nearest first. The uses in a response
    /// share the list.
    pub(super) fn go_fields<'a>(
        &'a self,
        f: &'a File,
        name: &'a str,
        expand: Expansion<'a, '_>,
    ) -> Answer<'a> {
        let names = matches!(expand, Expansion::Names);
        let mut page = match expand {
            Expansion::Page(lists) => Some(lists),
            Expansion::Names | Expansion::Full => None,
        };
        if let Some(&id) = (page.as_ref()).and_then(|p| p.go_fields.get(&(&*f.path, name))) {
            return Answer::Candidates { id };
        }
        let named = |d: &Definition| matches!(d.kind, Kind::Field | Kind::Type);
        let mut hits: Vec<_> = self.candidates(f, name).filter(|(_, d)| named(d)).collect();
        if hits.is_empty() {
            return Answer::None;
        }
        if names {
            return Answer::NameOnly;
        }
        let near = |o: &File| {
            o.path
                .split('/')
                .zip(f.path.split('/'))
                .take_while(|(a, b)| a == b)
                .count()
        };
        hits.sort_by_cached_key(|(o, _)| Reverse(near(o)));
        let choices = answer(hits, Badge::BestMatches);
        match &mut page {
            Some(lists) => {
                let id = lists.answers.len();
                lists.go_fields.insert((&f.path, name), id);
                lists.answers.push(choices);
                Answer::Candidates { id }
            }
            None => choices,
        }
    }
}
