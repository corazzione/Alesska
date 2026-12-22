//! Minimal detour-ownership registry shared with `apps/larp` (`title_opt`) and `tupdate`.

use std::sync::Mutex;

static OWNED: Mutex<Vec<usize>> = Mutex::new(Vec::new());

/// Records a title RVA replaced by `larp-recomp` so downstream patches skip it.
#[cfg(any(windows, test))]
pub(crate) fn record_installed(rva: usize) {
    let mut owned = OWNED.lock().unwrap_or_else(|e| e.into_inner());
    if !owned.contains(&rva) {
        owned.push(rva);
    }
}

/// Returns `true` if `larp-recomp` currently owns a detour at `rva`.
pub fn recomp_owns(rva: usize) -> bool {
    OWNED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&rva)
}

#[cfg(test)]
pub fn reset_for_test() {
    OWNED.lock().unwrap_or_else(|e| e.into_inner()).clear();
}
