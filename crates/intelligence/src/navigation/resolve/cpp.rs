//! A C++ namespace member reached through its namespace.
use super::*;

impl Index {
    /// The only declaration of a name, when it is a member of a named
    /// namespace and the use reaches that namespace: from inside it, through
    /// `n::` or after `using namespace n;`, or a forward declaration in it.
    /// Anything that could send the use
    /// elsewhere keeps the list: a second declaration, a call that
    /// argument-dependent lookup could resolve in another namespace, a
    /// `using` declaration of the name, a longer qualifier, or a file the
    /// parser cannot read cleanly.
    pub(super) fn cpp_namespace_member<'a>(
        &'a self,
        f: &'a File,
        n: &Occurrence,
    ) -> Option<Answer<'a>> {
        let g = f.symbols.grammar;
        let cpp = &f.symbols.cpp;
        let receiver = n.receiver.as_deref();
        if g != Grammar::Cpp
            || f.symbols.parse_error
            || self.incomplete
            || n.kind != OccurrenceKind::Reference
            || n.qualified != receiver.is_some_and(|r| !r.is_empty())
            || cpp.nested.contains(&n.byte)
        {
            return None;
        }
        let usings = cpp.usings.iter().filter(|(r, ..)| r.contains(&n.byte));
        let forward = cpp.forward.get(&n.byte);
        if receiver.is_none()
            && forward.is_none()
            && (cpp.calls.contains(&n.byte)
                || usings
                    .clone()
                    .any(|(_, s, directive)| !directive && *s == n.name)
                || f.cpp_owners(n).next().is_none() && !usings.clone().any(|u| u.2))
        {
            return None;
        }
        let mut hits = self
            .candidates(f, &n.name)
            .filter(|(_, d)| accepts_use(g, n, d.kind));
        let (other, d) = hits.next()?;
        if hits.next().is_some() {
            return None;
        }
        let owner = d.owner.as_deref()?;
        let site = &other.symbols.names[d.pos as usize];
        // The standard library is not read, so what a project adds to `std`
        // is never all of it.
        if owner == "std"
            || (other.symbols.containers.iter())
                .any(|(r, s)| &**s == owner && r.contains(&site.byte))
        {
            return None;
        }
        let reached = match (receiver, forward) {
            (Some(r), _) => owner.rsplit("::").next() == Some(r),
            // `struct S;` declares `S` in the namespace around it, and
            // `friend class S;` looks for it only there.
            (None, Some(namespace)) => *namespace && f.cpp_owners(n).next() == Some(owner),
            (None, None) => {
                f.cpp_owners(n).any(|o| o == owner)
                    || usings
                        .clone()
                        .any(|(_, s, directive)| *directive && &**s == owner)
            }
        };
        let badge = if std::ptr::eq(f, other) {
            Badge::Scoped
        } else {
            Badge::Resolved
        };
        reached.then(|| answer(vec![(other, d)], badge))
    }
}
