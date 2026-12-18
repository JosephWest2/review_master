//! Reusing a parameter or local name in many functions should not cost a
//! scan of every other function at each call (or at each receiver link).
use super::*;

const SMALL: usize = 16;

pub(super) struct Scopes {
    name: Name,
    // Each group holds non-overlapping scopes in source order. A file
    // variable, adjacent parameters and inner locals can use three groups.
    groups: Box<[Box<[u32]>]>,
}

// Class members participate in lexical lookup only at their declaration.
fn scope(symbols: &Symbols, d: &Definition) -> std::ops::Range<u32> {
    if d.js_member {
        let at = symbols.names[d.pos as usize].byte;
        at..at + 1
    } else {
        d.scope.clone()
    }
}

impl Scopes {
    pub(super) fn collect(symbols: &Symbols) -> Box<[Self]> {
        let mut scopes = Vec::new();
        'name: for (name, defs) in &symbols.definitions {
            if defs.len() <= SMALL {
                continue;
            }
            let mut groups: Vec<Vec<u32>> = vec![];
            for (slot, d) in defs.iter().enumerate() {
                let start = scope(symbols, d).start;
                if let Some(group) = groups
                    .iter_mut()
                    .find(|g| scope(symbols, &defs[*g.last().unwrap() as usize]).end <= start)
                {
                    group.push(slot as u32);
                } else if groups.len() < SMALL {
                    groups.push(vec![slot as u32]);
                } else {
                    // A crowd of overlapping declarations cannot benefit.
                    continue 'name;
                }
            }
            scopes.push(Self {
                name: name.clone(),
                groups: groups.into_iter().map(Vec::into_boxed_slice).collect(),
            });
        }
        scopes.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        scopes.into()
    }

    pub(super) fn estimated_bytes(&self) -> usize {
        size_of::<Self>()
            + size_of_val(&*self.groups)
            + self.groups.iter().map(|g| size_of_val(&**g)).sum::<usize>()
    }
}

impl Symbols {
    pub(in crate::navigation) fn bindings_at(
        &self,
        name: &str,
        at: u32,
    ) -> impl Iterator<Item = &Definition> {
        let defs = self.definitions.get(name).map_or(&[][..], Vec::as_slice);
        let indexed = (defs.len() > SMALL)
            .then(|| {
                let scopes = &self.js_methods.as_deref()?.scopes;
                let ix = scopes
                    .binary_search_by(|s| s.name.as_ref().cmp(name))
                    .ok()?;
                Some(&*scopes[ix].groups)
            })
            .flatten();
        let plain = if indexed.is_some() { &[] } else { defs };
        plain
            .iter()
            .chain(indexed.unwrap_or_default().iter().filter_map(move |group| {
                let ix = group.partition_point(|&s| scope(self, &defs[s as usize]).end <= at);
                Some(&defs[*group.get(ix)? as usize])
            }))
    }

    pub(super) fn js_name(&self, at: u32) -> Option<&Occurrence> {
        let n = &self.names[self.names.binary_search_by_key(&at, |n| n.byte).ok()?];
        (n.kind == OccurrenceKind::Reference).then_some(n)
    }

    fn js_bindings<'a>(&'a self, n: &Occurrence) -> impl Iterator<Item = &'a Definition> {
        // Labels are only visible to break and continue. In particular, a
        // label cannot absorb a write to a same-named outer receiver.
        self.bindings_at(&n.name, n.byte)
            .filter(move |d| d.kind != Kind::Label && d.visible_at(n))
    }

    pub(super) fn js_binding(&self, n: &Occurrence, write: bool) -> Option<&Definition> {
        let defs = self.js_bindings(n);
        // Do not make a crowded set of overlapping declarations a scan
        // of the whole file for every call. The existing list still works.
        if defs.size_hint().1.is_none_or(|n| n > 128) {
            return None;
        }
        let mut best = None;
        let mut depth = usize::MAX;
        for d in defs {
            // A type alias cannot absorb a write to an outer value.
            if write && d.kind == Kind::Type && !d.js_value_name {
                continue;
            }
            if d.scope.len() < depth {
                depth = d.scope.len();
                best = Some(d);
            } else if d.scope.len() == depth {
                best = None;
            }
        }
        best
    }

    pub(super) fn has_js_binding(&self, n: &Occurrence) -> bool {
        let mut defs = self.js_bindings(n);
        defs.size_hint().1.is_none_or(|n| n > 128) || defs.next().is_some()
    }
}
