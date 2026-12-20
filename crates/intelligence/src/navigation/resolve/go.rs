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
    /// types are followed through each type's hint.
    pub(super) fn go_key<'a>(&'a self, f: &'a File, ty: &str, name: &str, hops: u8) -> Key<'a> {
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
                let import = f.symbols.imports.iter().find(|i| i.alias == alias);
                match import.and_then(|i| self.go_path(&i.module)) {
                    Some(dir) => (t, Some(dir)),
                    None => return unseen(),
                }
            }
            None => (base, None),
        };
        let here = |o: &File| dir.map_or(package(f, o), |d| directory(&o.path) == d);
        let fields: Vec<_> = self
            .candidates(f, name)
            .filter(|(o, d)| d.kind == Kind::Field && d.owner.as_deref() == Some(t) && here(o))
            .collect();
        if !fields.is_empty() {
            return Key::Fields(fields);
        }
        let mut types = self
            .candidates(f, t)
            .filter(|(o, d)| d.kind == Kind::Type && d.owner.is_none() && here(o))
            .peekable();
        if types.peek().is_none() && dir.is_some() {
            return unseen();
        }
        for (o, d) in types {
            let hint = d.hint.as_deref().unwrap_or_default();
            let next = match hint.strip_prefix("[]") {
                _ if hint == "struct" && steps == 0 => return Key::Struct(Some((o, d))),
                Some(element) if steps > 0 => element.to_owned() + &"[]".repeat(steps - 1),
                None if hint != "struct" && hops < 8 => hint.to_owned() + &"[]".repeat(steps),
                _ => continue,
            };
            return self.go_key(o, &next, name, hops + 1);
        }
        Key::Value
    }

    /// Every field or type named `name`, nearest first.
    pub(super) fn go_fields<'a>(&'a self, f: &'a File, name: &str, expand: bool) -> Answer<'a> {
        let named = |d: &Definition| matches!(d.kind, Kind::Field | Kind::Type);
        let mut hits: Vec<_> = self.candidates(f, name).filter(|(_, d)| named(d)).collect();
        if hits.is_empty() {
            return Answer::None;
        }
        if !expand {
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
        answer(hits, Badge::BestMatches)
    }
}
