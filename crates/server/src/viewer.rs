//! Viewer reads resolve a saved review or exploration. Only explicit exploration
//! actions capture new snapshots from paths or revision names.
mod actions;
mod exploration;
mod markdown;
mod rows;
mod search;
mod tree;

use crate::Api;
use rvw_core::{Error, Result, Revision};
use rvw_git::{Comparison, Reader};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Which {
    Base,
    Head,
}

pub(super) struct Viewer {
    actions: actions::Windows,
    searches: Arc<tokio::sync::Semaphore>,
    capacity: Arc<tokio::sync::Semaphore>,
    cache: rows::Cache,
    quotes: rows::Lru<(rows::FileKey, bool), String>,
}

impl Default for Viewer {
    fn default() -> Self {
        Self {
            actions: Default::default(),
            searches: Arc::new(tokio::sync::Semaphore::new(2)),
            capacity: Arc::new(tokio::sync::Semaphore::new(2)),
            cache: Default::default(),
            quotes: Default::default(),
        }
    }
}

fn invalid(message: impl Into<String>) -> Error {
    Error::Invalid(message.into())
}
fn decode<T: for<'de> Deserialize<'de>>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|e| invalid(e.to_string()))
}
fn json(value: impl Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(&value).map_err(|_| invalid("Cannot encode viewer data"))
}
fn read_error(e: anyhow::Error) -> Error {
    if rvw_git::exhausted(&e) {
        Error::Descriptors
    } else {
        invalid("Cannot read this snapshot. Check the local repository and reader limits.")
    }
}

impl Api {
    pub(super) async fn viewer_request(&self, name: &str, mut input: Value) -> Result<Vec<u8>> {
        // Keep the permit in the blocking task even on disconnect.
        let permit = self
            .viewer
            .capacity
            .clone()
            .acquire_owned()
            .await
            .expect("viewer remains open");
        let fields = input
            .as_object_mut()
            .ok_or_else(|| invalid("Expected a JSON object"))?;
        let document = name == "markdown";
        if document && let Some(text) = fields.remove("text") {
            if !fields.is_empty() {
                return Err(invalid("Send Markdown text or a saved file"));
            }
            let text: String = decode(text)?;
            return tokio::task::spawn_blocking(move || {
                let _permit = permit;
                markdown::render(&text)
            })
            .await
            .map_err(|_| invalid("Cannot render Markdown"))?;
        }
        let (scope, revision) = self.viewer_subject(fields).await?;
        let tree = name == "file_tree";
        let code = self.code.clone();
        let viewer = self.viewer.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let reader = code.reader(&scope).map_err(read_error)?;
            if document {
                viewer.cache.document(&reader, &revision, decode(input)?)
            } else if tree {
                with_view(&reader, &revision, |view| {
                    tree::page(view, &revision, decode(input)?)
                })
            } else {
                viewer.cache.page(&reader, &revision, decode(input)?)
            }
        })
        .await
        .map_err(|_| invalid("Cannot prepare viewer data"))?
    }
}

fn with_view<T>(
    reader: &Reader,
    revision: &Revision,
    f: impl FnOnce(&Comparison<'_>) -> Result<T>,
) -> Result<T> {
    let result = {
        let (at, base) = reader.saved(revision).map_err(read_error)?;
        let view = reader.compare(&at, base.as_ref()).map_err(read_error)?;
        f(&view)
    };
    // Large manifests and parser trees leave tens of MiB in glibc's worker
    // arenas even after drop. Return free pages after a cold load, never
    // on a row cache hit. Other allocators manage this themselves.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: malloc_trim takes no pointers and is thread safe.
    unsafe {
        libc::malloc_trim(0);
    }
    result
}
