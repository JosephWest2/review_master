//! A file can declare one name hundreds of times, such as `err` or
//! `response` in each test of a large test file. A lookup then visits only
//! the declarations around the use instead of every one in the file.
use super::*;

/// Below this many declarations of a name, a scan is as fast.
const MANY: usize = 16;
const BLOCK: usize = 32;

#[derive(Default)]
pub(in crate::navigation) struct Scopes(HashMap<Name, Spans>);

struct Spans {
    // Scope start, scope end and place in the name's list, by start.
    starts: Vec<(u32, u32, u32)>,
    // The latest scope end in each BLOCK of `starts`.
    ends: Vec<u32>,
    // Name byte and place in the list, by byte.
    bytes: Vec<(u32, u32)>,
}

impl Scopes {
    pub(in crate::navigation) fn new(symbols: &Symbols) -> Self {
        // Only names with few scopes over any one place, such as locals in
        // many functions. Where many share one scope, as overloads do, most
        // apply at every use and the scan is as fast.
        let separate = |defs: &[Definition]| {
            let start = defs.iter().map(|d| d.scope.start).min().unwrap_or(0);
            let end = defs.iter().map(|d| d.scope.end).max().unwrap_or(0);
            let total: u64 = defs.iter().map(|d| d.scope.len() as u64).sum();
            total <= MANY as u64 / 2 * u64::from(end.saturating_sub(start))
        };
        let spans =
            (symbols.definitions.iter()).filter(|(_, defs)| defs.len() >= MANY && separate(defs));
        Scopes(
            spans
                .map(|(name, defs)| {
                    let places = defs.iter().zip(0..);
                    let mut starts: Vec<_> = places
                        .clone()
                        .map(|(d, i)| (d.scope.start, d.scope.end, i))
                        .collect();
                    starts.sort_unstable();
                    let ends = (starts.chunks(BLOCK))
                        .map(|c| c.iter().map(|s| s.1).max().unwrap_or(0))
                        .collect();
                    let mut bytes: Vec<_> = places
                        .map(|(d, i)| (symbols.names[d.pos as usize].byte, i))
                        .collect();
                    bytes.sort_unstable();
                    (
                        name.clone(),
                        Spans {
                            starts,
                            ends,
                            bytes,
                        },
                    )
                })
                .collect(),
        )
    }
}

pub(in crate::navigation) enum NamedAt<'a> {
    Scan(std::slice::Iter<'a, Definition>, &'a [Occurrence], u32),
    Listed(&'a [Definition], std::vec::IntoIter<u32>),
}

impl<'a> Iterator for NamedAt<'a> {
    type Item = &'a Definition;
    fn next(&mut self) -> Option<&'a Definition> {
        match self {
            NamedAt::Scan(defs, names, byte) => {
                (defs).find(|d| d.scope.contains(byte) || names[d.pos as usize].byte == *byte)
            }
            NamedAt::Listed(defs, places) => places.next().map(|i| &defs[i as usize]),
        }
    }
}

impl File {
    /// The declarations of `name` whose scope contains `byte` or whose
    /// name is at `byte`, in the order `named` gives them.
    pub(in crate::navigation) fn named_at<'a>(&'a self, name: &str, byte: u32) -> NamedAt<'a> {
        let defs = self
            .symbols
            .definitions
            .get(name)
            .map_or(&[][..], Vec::as_slice);
        let Some(spans) = self.scopes.0.get(name) else {
            return NamedAt::Scan(defs.iter(), &self.symbols.names, byte);
        };
        let before = spans.starts.partition_point(|s| s.0 <= byte);
        let mut places = Vec::new();
        for (block, &end) in spans.ends.iter().enumerate() {
            let first = block * BLOCK;
            if first >= before {
                break;
            }
            if end > byte {
                let last = (first + BLOCK).min(before);
                let around = spans.starts[first..last].iter().filter(|s| s.1 > byte);
                places.extend(around.map(|s| s.2));
            }
        }
        let at = spans.bytes.partition_point(|b| b.0 < byte);
        places.extend(
            spans.bytes[at..]
                .iter()
                .take_while(|b| b.0 == byte)
                .map(|b| b.1),
        );
        places.sort_unstable();
        places.dedup();
        NamedAt::Listed(defs, places.into_iter())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn symbols(g: Grammar, text: &str) -> Arc<Symbols> {
        Arc::new(
            g.symbols(text, Instant::now() + Duration::from_secs(5))
                .unwrap(),
        )
    }

    // Test files declare the same locals in hundreds of functions. The
    // index must give the declarations a scan gives at every byte, in the
    // same order, including at a scope's first and last byte.
    #[test]
    fn named_at_gives_what_a_scan_gives() {
        let cases = [
            (
                Grammar::Go,
                "package p\nvar err error\n",
                "func f{k}(err int) {{ err := 1; if err := 2; err > 0 {{ _ = err }}; _ = err }}\n",
            ),
            (
                Grammar::Python,
                "err = 0\n",
                "def f{k}(err):\n    err = 1\n    [err for err in err]\n    return err\n",
            ),
            (
                Grammar::CSharp,
                "class C {\n",
                "void F{k}(int err) {{ var x = err; {{ var err2 = x; }} foreach (var x2 in err) {{}} }}\n",
            ),
            (
                Grammar::Rust,
                "",
                "fn f{k}(err: u8) {{ let err = err; {{ let err = err; }} let _ = err; }}\n",
            ),
            (
                Grammar::Typescript,
                "let err = 0;\n",
                "function f{k}(err) {{ { let err = 1; err; } return err; }}\n",
            ),
            // A hoisted `var` is listed after an inner parameter whose scope
            // starts later: the index must give them in declaration order.
            (
                Grammar::Javascript,
                "",
                "function f{k}() {{ function g(err) {{ return err; }} var err = 1; return err; }}\n",
            ),
        ];
        for (g, head, body) in cases {
            let mut text = head.to_owned();
            for k in 0..40 {
                text += &body
                    .replace("{k}", &k.to_string())
                    .replace("{{", "{")
                    .replace("}}", "}");
            }
            if g == Grammar::CSharp {
                text += "}\n";
            }
            let mut index = Index::default();
            index.insert("a".into(), symbols(g, &text), false);
            let f = &index.files[0];
            assert!(!f.scopes.0.is_empty(), "{g:?} indexes nothing");
            let bytes = (0..=text.len() as u32 + 1).collect::<Vec<_>>();
            for name in f.symbols.definitions.keys() {
                for &byte in &bytes {
                    let scan = (f.named(name))
                        .filter(|d| {
                            d.scope.contains(&byte) || f.symbols.names[d.pos as usize].byte == byte
                        })
                        .map(|d| d as *const Definition);
                    let listed = f.named_at(name, byte).map(|d| d as *const Definition);
                    assert!(scan.eq(listed), "{g:?} {name} at {byte}");
                }
            }
        }
    }

    // A Go name is looked up in its package's other files. Only files with
    // the package's name can be among them, and their order is kept.
    #[test]
    fn package_candidates_are_the_package_hits_of_candidates() {
        let mut index = Index::default();
        for (path, text) in [
            ("a/x.go", "package a\nfunc Run() {}\n"),
            ("b/x.go", "package b\nfunc Run() {}\n"),
            ("a/y.go", "package a\nvar Run = 1\n"),
            ("c/x.go", "package a\nfunc Run() {}\n"),
            ("b/y.go", "package b\nfunc Run() {}\nfunc Other() {}\n"),
            // A local is never a package member, here or in the narrower walk.
            ("a/z.go", "package a\nfunc Other() { Run := 1; _ = Run }\n"),
        ] {
            index.insert(path.into(), symbols(Grammar::Go, text), false);
        }
        for f in &index.files {
            for name in ["Run", "Other", "Missing"] {
                let hit = |(o, d): Hit| (o.path.clone(), d.pos);
                let all = index
                    .candidates(f, name)
                    .filter(|(o, _)| o.symbols.package == f.symbols.package);
                // Wider, it gives every candidate, which the caller checks.
                let narrow = (index.package_candidates(f, name))
                    .filter(|(o, _)| o.symbols.package == f.symbols.package);
                assert!(all.map(hit).eq(narrow.map(hit)), "{} {name}", f.path);
            }
        }
    }
}
