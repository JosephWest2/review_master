use serde_json::Value;
use std::collections::BTreeSet;

use crate::{Anchor, Error, Id, Item, OptionSets, Result, Revision};

/// Incoming targets and payloads are untrusted. Only the kind knows their shape.
pub struct Prepare<'a> {
    pub scope: &'a str,
    pub review: Id,
    pub number: u32,
    /// None on an amendment. Keep the same snapshot and rules.
    pub payload: Option<Value>,
    /// None on a revision asks the kind to carry the list forward.
    pub items: Option<Vec<Item>>,
    pub previous: Option<&'a Revision>,
}

#[derive(Default)]
pub struct Prepared {
    pub payload: Value,
    pub rules: Value,
    pub items: Vec<Item>,
    /// Stable ids whose content changed, whether previously read or unread.
    pub changed: BTreeSet<String>,
    pub warnings: Vec<Value>,
    /// Exact identity eligible for gate checks, absent for unrelated subjects.
    pub identity: Option<String>,
    pub require_blocking: bool,
    pub require_read: bool,
}

/// JSON schemas exposed to callers by the daemon. Preparation and validation
/// still check constraints that depend on the submitted subject.
pub struct Schemas {
    pub payload: Value,
    pub target: Value,
    pub anchor: Value,
    pub response: Value,
}

pub trait Kind: Send + Sync + 'static {
    fn name(&self) -> &str;
    fn schemas(&self) -> Schemas;
    fn options(&self, _scope: &str) -> OptionSets {
        OptionSets::default()
    }

    /// Validate and prepare the subject, assign stable ids and complete the list.
    fn prepare(&self, request: Prepare<'_>) -> Result<Prepared>;

    /// Validate, summarise and quote an anchor. No revision for standalone threads.
    fn anchor(&self, scope: &str, revision: Option<&Revision>, data: Value) -> Result<Anchor>;

    /// Map from the original revision. None means the anchor is outdated.
    fn remap(
        &self,
        scope: &str,
        from: &Revision,
        to: &Revision,
        original: &Anchor,
    ) -> Result<Option<Anchor>>;

    fn validate_response(&self, _revision: &Revision, _option: &str, data: &Value) -> Result<()> {
        if data.is_null() {
            Ok(())
        } else {
            Err(Error::Invalid(
                "This kind takes no extra response data".into(),
            ))
        }
    }

    /// Release resources for a removed history entry. Must tolerate retries.
    fn cleanup(&self, _scope: &str, _review: Id, _revisions: &[Revision]) -> Result<()> {
        Ok(())
    }
}
