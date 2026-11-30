//! Records where every live [`super::ModelHandle`] to a traced model type was created, to find
//! what keeps a model alive after it should have been released.
//!
//! Tracing is on when `LIGHT_WARP_TRACE_HANDLES` holds a substring of the model's type name.
//! The live handles are written next to the `LIGHT_WARP_ENTITY_DUMP` file.

use std::backtrace::Backtrace;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;

use crate::EntityId;

static FILTER: LazyLock<Option<String>> =
    LazyLock::new(|| std::env::var("LIGHT_WARP_TRACE_HANDLES").ok());
static NEXT_TRACE_ID: AtomicU64 = AtomicU64::new(1);
static LIVE: LazyLock<Mutex<HashMap<u64, LiveHandle>>> = LazyLock::new(Default::default);

struct LiveHandle {
    model_id: EntityId,
    type_name: &'static str,
    created_at: Backtrace,
}

/// Starts tracking a new handle and returns its trace id, or 0 when its type is not traced.
pub(crate) fn record(model_id: EntityId, type_name: &'static str) -> u64 {
    let Some(filter) = FILTER.as_deref() else {
        return 0;
    };
    if !type_name.contains(filter) {
        return 0;
    }
    let trace_id = NEXT_TRACE_ID.fetch_add(1, Ordering::Relaxed);
    LIVE.lock().insert(
        trace_id,
        LiveHandle {
            model_id,
            type_name,
            created_at: Backtrace::force_capture(),
        },
    );
    trace_id
}

pub(crate) fn release(trace_id: u64) {
    if trace_id != 0 {
        LIVE.lock().remove(&trace_id);
    }
}

/// Live traced handles grouped by model and creation site, or `None` when tracing is off.
pub(crate) fn report() -> Option<String> {
    FILTER.as_ref()?;
    let live = LIVE.lock();
    let mut sites: HashMap<(EntityId, &'static str, String), usize> = HashMap::new();
    for handle in live.values() {
        let site = (
            handle.model_id,
            handle.type_name,
            handle.created_at.to_string(),
        );
        *sites.entry(site).or_default() += 1;
    }
    let mut sites: Vec<_> = sites.into_iter().collect();
    sites.sort_by(|a, b| a.0.0.cmp(&b.0.0).then_with(|| b.1.cmp(&a.1)));

    let mut out = format!("live traced handles: {}\n", live.len());
    for ((model_id, type_name, site), count) in sites {
        let _ = writeln!(out, "--- model {model_id} {type_name} x{count}\n{site}");
    }
    Some(out)
}
