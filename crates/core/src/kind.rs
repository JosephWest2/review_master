use serde_json::Value;
use std::collections::BTreeSet;

use crate::{Anchor, Error, Id, Item, OptionSets, Result, Revision};

/// Incoming targets and payloads are untrusted. Only the kind knows their shape.
pub struct Prepare<'a> {
    pub scope: &'a str,
    pub number: u32,
    pub payload: Value,
    pub previous: Option<&'a Revision>,
}

#[derive(Default)]
pub struct Prepared {
    pub payload: Value,
    pub rules: Value,
    pub settings_warnings: Vec<Value>,
    /// Exact identity eligible for gate checks, absent for unrelated subjects.
    pub identity: Option<String>,
    pub require_blocking: bool,
    pub require_read: bool,
}

/// Targets supplied for the current snapshot need no remapping.
pub enum ItemSource<'a> {
    New,
    /// Existing list, including standalone items. Reserve its ids when
    /// assigning new ones. Only the additions appear in the mutable slice.
    Addition(&'a [Item]),
    /// Same revision. Compare prepared targets for reused ids.
    Amendment(&'a [Item]),
    /// New revision with an explicit list. Compare content for reused ids.
    Replacement(&'a Revision),
    Inherited(&'a Revision),
}

#[derive(Default)]
pub struct ItemChanges {
    /// Stable ids whose target or content changed, whether previously read or unread.
    pub changed: BTreeSet<String>,
    /// Stable ids with a range whose own text differs from the previous
    /// revision's, even if the item's content as a whole does not.
    pub ranges_changed: BTreeSet<String>,
    /// Advice for the submitting agent only, omitted from shared views.
    pub warnings: Vec<Value>,
}

/// JSON schemas exposed to callers by the daemon. Preparation and validation
/// still check constraints that depend on the submitted subject.
pub struct Schemas {
    pub payload: Value,
    pub target: Value,
    pub anchor: Value,
    pub response: Value,
}

/// The store checks the session, mode, follows, submitted item ids, sections,
/// addressed threads and option sets before preparation. The kind validates
/// opaque targets and payloads. `options` runs on the store thread and
/// `validate_response` runs inside the write transaction. Both must be cheap
/// and must not access the repository.
///
/// prepare, prepare_items, anchor and remap run away from SQLite with no transaction open.
/// Calls can overlap, fail or be discarded if the review changes. They may
/// read a repository and write content-addressed objects. They must leave no
/// other effects behind and must never name resources after a review.
///
/// A short transaction checks the snapshot again and saves the revision.
/// Only after commit does pin receive the review id. A failed pin leaves the
/// revision in place with a warning. Cleanup follows committed removal.
/// Both run off the store thread and must tolerate repeats, partial work and
/// a crash between commit and either call. The store retries in the background
/// on startup and after failures. A timeout releases the caller, but callbacks
/// for the same review stay serialized. Bound repository I/O so a late callback
/// can finish. Cleanup must work even if pin never ran. Ids are never recycled.
pub trait Kind: Send + Sync + 'static {
    fn name(&self) -> &str;
    fn schemas(&self) -> Schemas;
    fn options(&self, scope: &str) -> OptionSets;

    /// Freeze settings for a submission off the store thread, after replay.
    fn configured(&self, _scope: &str) -> Result<Option<std::sync::Arc<dyn Kind>>> {
        Ok(None)
    }
    fn default_mode(&self) -> crate::Mode {
        crate::Mode::Blocking
    }

    /// Resolve the subject independently of the reading list.
    fn prepare(&self, request: Prepare<'_>) -> Result<Prepared>;

    /// Refuse a payload that names another subject than this revision, or
    /// presents it in another way. Fields the payload leaves out agree.
    fn describes(&self, _scope: &str, _revision: &Revision, _payload: Value) -> Result<()> {
        Err(Error::Invalid(
            "This kind cannot compare a payload with a revision".into(),
        ))
    }

    /// Reconstruct a missing blocking requirement off the store thread, using
    /// only the rules and subject saved with the revision.
    fn legacy_requires_blocking(&self, _scope: &str, _revision: &Revision) -> Result<bool> {
        Ok(false)
    }

    /// Validate targets and assign stable ids in place. A standalone list
    /// has no revision. On carry-forward, map the previous
    /// targets onto the new subject and report changes by id. If a target
    /// disappeared, keep the item, mark the target as no longer present and
    /// report the id as changed. This must never fail a revision. Replacement
    /// may receive these mapped items alongside already prepared additions.
    /// Prepared targets must be stable under repeated preparation.
    fn prepare_items(
        &self,
        scope: &str,
        revision: Option<&Revision>,
        source: ItemSource<'_>,
        items: &mut [Item],
    ) -> Result<ItemChanges>;

    /// The payload of the version that the lines of these new items of a scope's list are
    /// from: the snapshot, or the scope as it is now. It keeps their text.
    fn origin(
        &self,
        _scope: &str,
        _snapshot: Option<&Revision>,
        _items: &[Item],
    ) -> Result<Option<Value>> {
        Ok(None)
    }

    /// Give the items of a scope's list the lines that their code has in this version, or in
    /// the scope as it is now, and mark those whose lines are gone. Only an item that could
    /// not be looked for still has its origin afterwards.
    fn follow(&self, _scope: &str, _to: Option<&Revision>, _items: &mut [Item]) -> Result<()> {
        Ok(())
    }

    /// Can equal prepared targets identify the same place in this snapshot?
    /// Items without a current location match only by id.
    fn has_location(&self, _target: &Value) -> bool {
        true
    }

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

    fn validate_response(
        &self,
        _revision: &Revision,
        _option: Option<&str>,
        data: &Value,
    ) -> Result<()> {
        if data.is_null() {
            Ok(())
        } else {
            Err(Error::Invalid(
                "This kind takes no extra response data".into(),
            ))
        }
    }

    /// Retain the committed subject under this review and revision number.
    fn pin(&self, _scope: &str, _review: Id, _revision: &Revision) -> Result<()> {
        Ok(())
    }

    /// Release all resources named for this review.
    fn cleanup(&self, _scope: &str, _review: Id) -> Result<()> {
        Ok(())
    }
}
