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
        // Only names whose scopes mostly do not overlap, such as locals in
        // many functions. Where many share one scope, as overloads do, most
        // apply at every use and the scan is as fast.
        let separate = |defs: &[Definition]| {
            let start = defs.iter().map(|d| d.scope.start).min().unwrap_or(0);
            let end = defs.iter().map(|d| d.scope.end).max().unwrap_or(0);
            let total: u64 = defs.iter().map(|d| d.scope.len() as u64).sum();
            total <= 2 * u64::from(end.saturating_sub(start))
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
