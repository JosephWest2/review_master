//! The fields we read from https://github.com/scip-code/scip/blob/main/scip.proto.
//! Decode nested documents individually. In particular, never follow project_root
//! or treat an indexer's absolute paths as locations on this machine.
use anyhow::{Result, bail, ensure};
use prost::{
    Message, Oneof,
    bytes::Bytes,
    encoding::{DecodeContext, WireType, decode_key, skip_field, string},
};

use super::Limit;

#[derive(Message)]
pub(super) struct Metadata {
    #[prost(message, optional, tag = "2")]
    pub tool: Option<Tool>,
}
#[derive(Message)]
pub(super) struct Tool {
    #[prost(string, tag = "1")]
    pub name: String,
}

#[derive(Message)]
#[cfg_attr(test, derive(Clone))]
pub(super) struct Document {
    #[prost(string, tag = "1")]
    pub relative_path: String,
    #[prost(bytes = "bytes", repeated, tag = "2")]
    pub occurrences: Vec<Bytes>,
    #[prost(message, repeated, tag = "3")]
    pub symbols: Vec<Symbol>,
    #[prost(string, tag = "5")]
    pub text: String,
    #[prost(int32, tag = "6")]
    pub position_encoding: i32,
}

#[derive(Message)]
#[cfg_attr(test, derive(Clone))]
pub(super) struct Symbol {
    #[prost(string, tag = "1")]
    pub symbol: String,
    #[prost(string, repeated, tag = "3")]
    pub documentation: Vec<String>,
    #[prost(string, tag = "6")]
    pub display_name: String,
    #[prost(message, optional, tag = "7")]
    pub signature: Option<Signature>,
}
#[derive(Message)]
#[cfg_attr(test, derive(Clone))]
pub(super) struct Signature {
    #[prost(string, tag = "5")]
    pub text: String,
}

#[derive(Message)]
pub(super) struct Occurrence {
    #[prost(int32, repeated, tag = "1")]
    pub range: Vec<i32>,
    #[prost(string, tag = "2")]
    pub symbol: String,
    #[prost(int32, tag = "3")]
    pub roles: i32,
    #[prost(string, repeated, tag = "4")]
    pub documentation: Vec<String>,
    #[prost(oneof = "Range", tags = "8, 9")]
    pub typed_range: Option<Range>,
}

#[derive(Oneof)]
pub(super) enum Range {
    #[prost(message, tag = "8")]
    Single(Single),
    #[prost(message, tag = "9")]
    Multi(Multi),
}

#[derive(Message)]
pub(super) struct Single {
    #[prost(int32, tag = "1")]
    pub line: i32,
    #[prost(int32, tag = "2")]
    pub start: i32,
    #[prost(int32, tag = "3")]
    pub end: i32,
}

#[derive(Message)]
pub(super) struct Multi {
    #[prost(int32, tag = "1")]
    pub line: i32,
    #[prost(int32, tag = "2")]
    pub start: i32,
    #[prost(int32, tag = "3")]
    pub last_line: i32,
    #[prost(int32, tag = "4")]
    pub end: i32,
}

impl Occurrence {
    pub fn bounds(&self) -> Result<[usize; 4]> {
        let bounds = match &self.typed_range {
            Some(Range::Single(r)) => [r.line, r.start, r.line, r.end],
            Some(Range::Multi(r)) => [r.line, r.start, r.last_line, r.end],
            None => match self.range[..] {
                [l, a, b] => [l, a, l, b],
                [l, a, r, b] => [l, a, r, b],
                _ => bail!("Invalid SCIP range"),
            },
        };
        let [l, a, r, b] = bounds;
        ensure!(
            l >= 0 && a >= 0 && b >= 0 && (l, a) <= (r, b),
            "Invalid SCIP range"
        );
        Ok(bounds.map(|x| x as usize))
    }
}

pub(super) struct Index {
    pub tool: String,
    pub documents: Vec<(String, Bytes)>,
    pub external: Vec<Bytes>,
}

// Check the number of nested records before allocating their vectors.
// This first pass also gathers paths for reading saved blobs in batches.
fn document_path(
    mut record: Bytes,
    sites: &mut u64,
    symbols: &mut u64,
    site_limit: &Limit,
    symbol_limit: &Limit,
) -> Result<String> {
    let mut vectors = 0;
    let mut path = String::new();
    while !record.is_empty() {
        let (tag, wire) = decode_key(&mut record)?;
        match tag {
            1 => {
                string::merge(wire, &mut path, &mut record, DecodeContext::default())?;
                continue;
            }
            2 => {
                *sites += 1;
                site_limit.count(*sites)?;
                vectors += size_of::<Bytes>();
            }
            3 => {
                *symbols += 1;
                symbol_limit.count(*symbols)?;
                vectors += size_of::<Symbol>();
            }
            _ => {}
        }
        skip_field(wire, tag, &mut record, DecodeContext::default())?;
    }
    ensure!(
        vectors <= 32 << 20,
        "SCIP document needs {vectors} bytes of vectors (maximum 32 MiB). Index a narrower scope."
    );
    Ok(path)
}

pub(super) fn read(mut input: Bytes, [_, docs, syms, occurrences]: &[Limit; 4]) -> Result<Index> {
    let mut path_bytes = 0;
    let mut metadata = None;
    let mut documents = Vec::new();
    let mut external = Vec::new();
    let mut sites = 0;
    let mut symbols = 0;
    while !input.is_empty() {
        let (tag, wire) = decode_key(&mut input)?;
        if !matches!(tag, 1..=3) {
            skip_field(wire, tag, &mut input, DecodeContext::default())?;
            continue;
        }
        ensure!(wire == WireType::LengthDelimited, "Invalid SCIP message");
        let len = prost::decode_length_delimiter(&mut input)?;
        ensure!(
            len <= 16 << 20,
            "SCIP record declares {len} bytes (maximum 16 MiB). Index a narrower scope."
        );
        ensure!(
            len <= input.len(),
            "Truncated SCIP record: expected {len} bytes, got {}",
            input.len()
        );
        let record = input.split_to(len);
        match tag {
            1 => {
                ensure!(metadata.is_none(), "Repeated SCIP metadata");
                metadata = Some(Metadata::decode(record)?);
            }
            2 => {
                docs.count(documents.len() as u64 + 1)?;
                let path =
                    document_path(record.clone(), &mut sites, &mut symbols, occurrences, syms)?;
                path_bytes += path.capacity();
                ensure!(
                    path_bytes <= 16 << 20,
                    "SCIP paths need {path_bytes} bytes (maximum 16 MiB). Index a narrower scope."
                );
                documents.push((path, record));
            }
            _ => {
                symbols += 1;
                syms.count(symbols)?;
                external.push(record);
            }
        }
    }
    ensure!(!documents.is_empty(), "No documents in this SCIP index");
    let tool = metadata
        .and_then(|m| m.tool)
        .map(|t| t.name)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "SCIP".into());
    Ok(Index {
        tool,
        documents,
        external,
    })
}
