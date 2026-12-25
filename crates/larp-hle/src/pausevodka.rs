//! The title's pause menu Store row becomes VODKA Menu: Accept on it opens
//! the settings menu (F10) over the pause menu.
//!
//! Ported from letilav0/VISE `core/src/game_ui.cpp` (MIT) pause rows. The
//! attach hook relabels the Store row, the send and route hooks track focus
//! on it and take its Accept, and the text hook serves its label.
//!
//! Every read of title memory runs under [`larp_gpu::seh::guard`]; a fault
//! turns the hooks off (Accept on the row opens the Store again; a label
//! already set stays) instead of ending the process.

use std::ffi::c_char;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use larp_game::hooks::{Function, PauseVodka};
use larp_gpu::seh::guard;

/// The stock Settings row's label.
const SETTINGS: u32 = 0x2226_FB22;
/// Our label's hash, in the range VISE served its own strings from.
const LABEL: u32 = 0x4C41_5254;
/// Stock rows: Map, Game, Store, Help, Photo Studio, Settings (1.0.2.1).
const STORE_INDEX: usize = 2;
const SETTINGS_INDEX: usize = 5;
/// The pause screen's entry in the HUD screen manager.
const PAUSE_SCREEN: u32 = 0x01C4_6AD2;
/// What the title's text lookup writes for a string found in any table.
const ANY_TABLE: u64 = 0xFFFF_FFFE_A5B6_7FD4;

// Widgets.
const CHILD_COUNT: usize = 0x16C;
const CHILD_ARRAY: usize = 0x170;
const TEXT_RESOLVED: usize = 0x190;
const TEXT_LABEL: usize = 0x198;
const CHILDREN_LIMIT: u32 = 512;
const DEPTH_LIMIT: usize = 32;
const NODE_LIMIT: usize = 4096;
const TEXT_DEPTH_LIMIT: usize = 8;

#[derive(Clone, Copy)]
struct Runtime {
    base: usize,
    t: PauseVodka,
}

static RUNTIME: OnceLock<Runtime> = OnceLock::new();
/// Off until every hook is in, and for good after a fault.
static READY: AtomicBool = AtomicBool::new(false);

static ATTACH: AtomicUsize = AtomicUsize::new(0);
static SEND: AtomicUsize = AtomicUsize::new(0);
static ROUTE: AtomicUsize = AtomicUsize::new(0);
static TEXT: AtomicUsize = AtomicUsize::new(0);

struct State {
    /// The Store row's widget in the attached pause list, relabeled.
    widget: usize,
    focused: bool,
    /// Focus that arrived through `router` with these binding counts.
    focus_live: bool,
    router: usize,
    counts: [u32; 3],
    stamp_pending: bool,
}

static STATE: Mutex<State> =
    Mutex::new(State { widget: 0, focused: false, focus_live: false, router: 0, counts: [0; 3], stamp_pending: false });

thread_local! {
    /// The router whose dispatch is running on this thread.
    static ROUTE_SCOPE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn ready() -> Option<&'static Runtime> {
    READY.load(Ordering::Acquire).then(|| RUNTIME.get()).flatten()
}

fn turn_off(what: &str) {
    if READY.swap(false, Ordering::AcqRel) {
        tracing::warn!("pause Alesska Menu: {what} faulted; the row opens the Store until the game restarts");
    }
}

/// `guard`, and a fault turns the hooks off.
fn read<T>(what: &str, f: impl FnOnce() -> T) -> Option<T> {
    // SAFETY: callers pass only lock-free reads and writes of title memory;
    // values in the closures require no cleanup if SEH skips their frames.
    let value = unsafe { guard(f) };
    if value.is_none() {
        turn_off(what);
    }
    value
}

pub struct InstallError {
    pub message: String,
    pub rolled_back: bool,
}

// ---------------------------------------------------------------------------
// Title memory. Callers run these under `guard`.

unsafe fn rd(at: usize) -> usize {
    unsafe { (at as *const usize).read_unaligned() }
}
unsafe fn rd_u32(at: usize) -> u32 {
    unsafe { (at as *const u32).read_unaligned() }
}
unsafe fn rd_u16(at: usize) -> u16 {
    unsafe { (at as *const u16).read_unaligned() }
}
unsafe fn rd_u8(at: usize) -> u8 {
    unsafe { (at as *const u8).read() }
}

type IsPanel = unsafe extern "C" fn(usize) -> usize;

impl Runtime {
    fn is(&self, widget: usize, rva: usize) -> bool {
        // SAFETY: under the caller's guard.
        widget != 0 && unsafe { rd(widget) } == self.base + rva
    }
}

// ---------------------------------------------------------------------------
// The attached widgets: find the Store row and relabel it.

unsafe fn children(rt: &Runtime, node: usize) -> Option<(usize, u32)> {
    // SAFETY: a function of this image with this signature, by the table.
    // Called under `guard`: a fault there unwinds its frames without their
    // cleanup, so only lock-free title functions like this type check may be.
    let is_panel: IsPanel = unsafe { std::mem::transmute_copy(&(rt.base + rt.t.is_panel)) };
    // A leaf has other data at +0x16C/+0x170.
    if node == 0 || unsafe { is_panel(node) } == 0 {
        return None;
    }
    let count = unsafe { rd_u32(node + CHILD_COUNT) };
    let array = unsafe { rd(node + CHILD_ARRAY) };
    (array != 0 && count != 0 && count <= CHILDREN_LIMIT).then_some((array, count))
}

fn is_text(rt: &Runtime, node: usize) -> bool {
    rt.is(node, rt.t.text_vtables[0]) || rt.is(node, rt.t.text_vtables[1])
}

unsafe fn has_text(rt: &Runtime, node: usize, hash: u32, depth: usize) -> bool {
    if node == 0 || depth > TEXT_DEPTH_LIMIT {
        return false;
    }
    if is_text(rt, node) && unsafe { rd_u32(node + TEXT_LABEL) } == hash {
        return true;
    }
    let Some((array, count)) = (unsafe { children(rt, node) }) else {
        return false;
    };
    (0..count as usize).any(|i| unsafe { has_text(rt, rd(array + i * 8), hash, depth + 1) })
}

/// [`LABEL`] on each text of `node`; the icon and the rest stay Store's.
unsafe fn relabel(rt: &Runtime, node: usize, depth: usize) {
    if node == 0 || depth > TEXT_DEPTH_LIMIT {
        return;
    }
    // Rewriting a label already set would drop its resolved text each attach.
    if is_text(rt, node) && unsafe { rd_u32(node + TEXT_LABEL) } != LABEL {
        unsafe {
            ((node + TEXT_LABEL) as *mut u32).write_unaligned(LABEL);
            ((node + TEXT_RESOLVED) as *mut usize).write_unaligned(0);
        }
    }
    if let Some((array, count)) = unsafe { children(rt, node) } {
        for i in 0..count as usize {
            unsafe { relabel(rt, rd(array + i * 8), depth + 1) };
        }
    }
}

/// The pause list's Store row, found by the stock Settings row after it.
unsafe fn find_store(rt: &Runtime, node: usize, depth: usize, nodes: &mut usize) -> usize {
    if node == 0 || depth > DEPTH_LIMIT || *nodes >= NODE_LIMIT {
        return 0;
    }
    *nodes += 1;
    let Some((array, count)) = (unsafe { children(rt, node) }) else {
        return 0;
    };
    let mut rows = [0usize; SETTINGS_INDEX + 1];
    let mut row_count = 0;
    for i in 0..count as usize {
        let child = unsafe { rd(array + i * 8) };
        if rt.is(child, rt.t.row_vtable) {
            if row_count < rows.len() {
                rows[row_count] = child;
            }
            row_count += 1;
        }
    }
    if row_count > SETTINGS_INDEX && unsafe { has_text(rt, rows[SETTINGS_INDEX], SETTINGS, 0) } {
        return rows[STORE_INDEX];
    }
    for i in 0..count as usize {
        let found = unsafe { find_store(rt, rd(array + i * 8), depth + 1, nodes) };
        if found != 0 {
            return found;
        }
    }
    0
}

fn on_attach(rt: &Runtime, root: usize) {
    let found = read("the pause list walk", || unsafe {
        let store = find_store(rt, root, 0, &mut 0);
        if store != 0 {
            relabel(rt, store, 0);
        }
        store
    });
    let Some(store) = found else {
        return;
    };
    if store != 0 {
        let mut s = state();
        clear_focus(&mut s, true);
        s.widget = store;
    }
}

// ---------------------------------------------------------------------------
// Focus and input.

fn is_open(rt: &Runtime) -> bool {
    read("the pause screen check", || unsafe {
        // Holds a pointer to the HUD screen manager.
        let manager = rd(rt.base + rt.t.screen_manager);
        if manager == 0 {
            return false;
        }
        let count = rd_u16(manager + 0x28);
        let entries = rd(manager + 0x20);
        if entries == 0 || count > 512 {
            return false;
        }
        for i in 0..count as usize {
            let entry = entries + i * 0x10;
            if rd_u32(entry) != PAUSE_SCREEN {
                continue;
            }
            let screen = rd(entry + 8);
            if screen == 0 {
                return false;
            }
            // State 2 while shown; 1 in play.
            let visibility = rd_u32(screen + 0x34);
            return rd_u8(screen + 0x3A) == 2
                && rd_u16(screen + 0x38) == 0
                && (visibility & 2 != 0 || visibility & 1 == 0);
        }
        false
    })
    .unwrap_or(false)
}

/// An event's or message's vtable, as an offset into the image.
fn event_offset(rt: &Runtime, event: usize) -> Option<usize> {
    let vtable = read("an event read", || unsafe { rd(event) })?;
    (vtable != 0 && vtable >= rt.base).then(|| vtable - rt.base)
}

fn router_counts(router: usize) -> Option<[u32; 3]> {
    if router == 0 {
        return None;
    }
    read("a router read", || unsafe { [rd_u32(router + 0x0C), rd_u32(router + 0x1C), rd_u32(router + 0x2C)] })
}

fn clear_focus(s: &mut State, closing: bool) {
    s.focused = false;
    s.focus_live = false;
    if closing {
        s.widget = 0;
        s.router = 0;
        s.counts = [0; 3];
        s.stamp_pending = false;
    }
}

fn before_send(rt: &Runtime, widget: usize, message: usize) {
    let offset = event_offset(rt, message);
    let gained = offset == Some(rt.t.focus_gained);
    if !gained && offset != Some(rt.t.focus_lost) {
        return;
    }
    let open = is_open(rt);
    let mut s = state();
    let ours = widget != 0 && widget == s.widget;
    if !open {
        clear_focus(&mut s, true);
    } else if gained {
        clear_focus(&mut s, false);
        s.focused = ours;
        if ours {
            let scope = ROUTE_SCOPE.get();
            if let Some(counts) = router_counts(scope) {
                s.router = scope;
                s.counts = counts;
                s.stamp_pending = true;
                s.focus_live = true;
            } else if router_counts(s.router).is_some_and(|c| c == s.counts) {
                s.focus_live = true;
            }
        }
    } else if ours {
        clear_focus(&mut s, false);
    }
}

/// True when `event` is Accept on the focused VODKA Menu row: it opens the
/// settings menu instead of Store's bindings.
fn take_accept(rt: &Runtime, router: usize, event: usize) -> bool {
    let open = is_open(rt);
    let live = {
        let mut s = state();
        if !open {
            clear_focus(&mut s, true);
            return false;
        }
        let owns = router != 0 && router == s.router && router_counts(router) == Some(s.counts);
        if !owns {
            clear_focus(&mut s, false);
        }
        owns && s.focused && s.focus_live
    };
    if !live || event == 0 || event_offset(rt, event) != Some(rt.t.accept) {
        return false;
    }
    crate::settings::request_open();
    true
}

fn after_route(rt: &Runtime, router: usize) {
    let open = is_open(rt);
    let mut s = state();
    if !open {
        clear_focus(&mut s, true);
    } else if s.stamp_pending && s.router == router && ROUTE_SCOPE.get() != router {
        // The router rebinds the focused row's commands while focus moves;
        // its settled counts are those a later Accept through it reads.
        s.stamp_pending = false;
        if s.focus_live
            && let Some(counts) = router_counts(router)
        {
            s.counts = counts;
        }
    }
}

// ---------------------------------------------------------------------------
// The label.

#[repr(C)]
struct TextEntry {
    vtable: *const *const (),
    text: *const c_char,
}
#[repr(transparent)]
struct Shared<T>(T);
// SAFETY: immutable statics of pointers to statics.
unsafe impl<T> Sync for Shared<T> {}

extern "C" fn text_get(entry: *const TextEntry, _: i32, record: usize) -> bool {
    if entry.is_null() || record == 0 {
        return false;
    }
    // SAFETY: the title calls slot 1 with the entry we returned and its record.
    unsafe { ((record + 0x18) as *mut *const c_char).write_unaligned((*entry).text) };
    true
}

extern "C" fn text_other(_: usize, _: i32, _: usize) -> bool {
    false
}

static TEXT_VTABLE: Shared<[*const (); 6]> = Shared([
    text_other as *const (),
    text_get as *const (),
    text_other as *const (),
    text_other as *const (),
    text_other as *const (),
    text_other as *const (),
]);

static ENTRY: Shared<TextEntry> = Shared(TextEntry { vtable: TEXT_VTABLE.0.as_ptr(), text: c"Alesska Menu".as_ptr() });

fn text_entry(hash: u32) -> Option<usize> {
    (hash == LABEL).then_some(&ENTRY.0 as *const TextEntry as usize)
}

// ---------------------------------------------------------------------------
// The hooks.

macro_rules! original {
    ($slot:expr, $ty:ty) => {{
        let at = $slot.load(Ordering::Acquire);
        // SAFETY: the trampoline `detour` stored for a function of this signature.
        unsafe { std::mem::transmute::<usize, $ty>(at) }
    }};
}

extern "C" fn attach_hook(node: usize, root: usize, first: u8) {
    if let Some(rt) = ready()
        && root != 0
    {
        on_attach(rt, root);
    }
    let original = original!(ATTACH, unsafe extern "C" fn(usize, usize, u8));
    unsafe { original(node, root, first) }
}

extern "C" fn send_hook(widget: usize, message: usize) {
    if let Some(rt) = ready()
        && widget != 0
        && message != 0
    {
        before_send(rt, widget, message);
    }
    let original = original!(SEND, unsafe extern "C" fn(usize, usize));
    unsafe { original(widget, message) }
}

extern "C" fn route_hook(router: usize, event: usize) -> i32 {
    let original = original!(ROUTE, unsafe extern "C" fn(usize, usize) -> i32);
    let Some(rt) = ready() else {
        return unsafe { original(router, event) };
    };
    if take_accept(rt, router, event) {
        return 1;
    }
    let outer = ROUTE_SCOPE.replace(router);
    let handled = unsafe { original(router, event) };
    ROUTE_SCOPE.set(outer);
    after_route(rt, router);
    handled
}

extern "C" fn text_hook(table: usize, hash: u32, exact: u8, table_found: usize) -> usize {
    if let Some(entry) = text_entry(hash) {
        let written = read("the label lookup", || unsafe {
            for at in [table, table_found] {
                if at != 0 {
                    (at as *mut u64).write_unaligned(ANY_TABLE);
                }
            }
        });
        if written.is_some() {
            return entry;
        }
    }
    let original = original!(TEXT, unsafe extern "C" fn(usize, u32, u8, usize) -> usize);
    unsafe { original(table, hash, exact, table_found) }
}

// ---------------------------------------------------------------------------
// Install.

/// Checks every function and vtable this needs, then puts the four hooks in;
/// on any error nothing stays changed.
///
/// # Safety
/// `base` is the mapped title image `t` was made for, and none of its threads
/// runs yet.
pub unsafe fn install(base: usize, t: &PauseVodka) -> Result<(), InstallError> {
    let refused = |message: String| InstallError { message, rolled_back: true };
    for &(rva, bytes) in t.prologues {
        // SAFETY: inside the mapped image, by the caller.
        if unsafe { std::slice::from_raw_parts((base + rva) as *const u8, bytes.len()) } != bytes {
            return Err(refused(format!("unexpected code at title+{rva:#x}")));
        }
    }
    for &(at, value) in t.vtables {
        // SAFETY: as above.
        if unsafe { rd(base + at) } != base + value {
            return Err(refused(format!("unexpected pointer at title+{at:#x}")));
        }
    }
    RUNTIME
        .set(Runtime { base, t: *t })
        .map_err(|_| refused("already installed".into()))?;

    let hooks: [(&Function, usize, &AtomicUsize); 4] = [
        (&t.attach, attach_hook as *const () as usize, &ATTACH),
        (&t.send, send_hook as *const () as usize, &SEND),
        (&t.route, route_hook as *const () as usize, &ROUTE),
        (&t.text_lookup, text_hook as *const () as usize, &TEXT),
    ];
    let mut placed: Vec<(usize, Vec<u8>)> = Vec::new();
    for (f, hook, original) in hooks {
        let at = base + f.rva;
        // SAFETY: a function start of this idle image whose first bytes the
        // table gives as whole instructions; the hooks live for the process.
        if let Err(e) = unsafe { larp_loader::detour(at, f.entry, f.rip_relative, hook, original) } {
            let mut failed = Vec::new();
            for (at, entry) in placed.iter().rev() {
                // SAFETY: the bytes `detour` wrote over `entry` are read back
                // and replaced, nothing running them yet.
                let now = unsafe { std::slice::from_raw_parts(*at as *const u8, entry.len()) }.to_vec();
                if let Err(e) = unsafe { larp_loader::patch(*at, &now, entry) } {
                    failed.push(e.to_string());
                }
            }
            let rolled_back = failed.is_empty();
            return Err(InstallError {
                message: format!(
                    "title+{:#x}: {e}; rollback: {}",
                    f.rva,
                    if rolled_back { "ok".into() } else { failed.join(", ") }
                ),
                rolled_back,
            });
        }
        placed.push((at, f.entry.to_vec()));
    }
    READY.store(true, Ordering::Release);
    tracing::info!("pause Alesska Menu: the Store row opens the settings menu");
    Ok(())
}

// The fault cases need MSVC's `__try` (`larp_gpu::seh`).
#[cfg(all(test, target_env = "msvc"))]
mod tests {
    use super::*;
    use std::ffi::CStr;

    /// The tests share `STATE`.
    static SERIAL: Mutex<()> = Mutex::new(());

    static ROW_VT: u8 = 0;
    static TEXT_VT: u8 = 0;
    static PANEL_VT: u8 = 0;
    static FOCUS_GAINED: u8 = 0;
    static FOCUS_LOST: u8 = 0;
    static ACCEPT: u8 = 0;
    static NO_MANAGER: usize = 0;

    fn addr<T>(x: &'static T) -> usize {
        x as *const T as usize
    }

    const NO_FN: Function = Function { rva: 0, entry: &[], rip_relative: &[] };

    fn runtime(screen_manager: usize) -> Runtime {
        Runtime {
            base: 0,
            t: PauseVodka {
                attach: NO_FN,
                send: NO_FN,
                route: NO_FN,
                text_lookup: NO_FN,
                is_panel: is_panel as *const () as usize,
                prologues: &[],
                vtables: &[],
                row_vtable: addr(&ROW_VT),
                text_vtables: [addr(&TEXT_VT), addr(&TEXT_VT)],
                focus_gained: addr(&FOCUS_GAINED),
                focus_lost: addr(&FOCUS_LOST),
                accept: addr(&ACCEPT),
                screen_manager,
            },
        }
    }

    fn leak<T>(value: T) -> usize {
        Box::leak(Box::new(value)) as *mut T as usize
    }

    fn set(at: usize, value: usize) {
        unsafe { (at as *mut usize).write_unaligned(value) };
    }

    // Widgets: +0 vtable, +0x16C child count, +0x170 children, +0x190
    // resolved text, +0x198 label.
    unsafe extern "C" fn is_panel(node: usize) -> usize {
        let vt = unsafe { rd(node) };
        if vt == addr(&ROW_VT) || vt == addr(&PANEL_VT) { node } else { 0 }
    }

    fn widget(vtable: usize, kids: &[usize]) -> usize {
        let w = leak([0u64; 0x40]);
        set(w, vtable);
        if !kids.is_empty() {
            let array = Box::leak(kids.to_vec().into_boxed_slice()).as_ptr() as usize;
            unsafe { ((w + CHILD_COUNT) as *mut u32).write_unaligned(kids.len() as u32) };
            set(w + CHILD_ARRAY, array);
        }
        w
    }

    fn text(label: u32) -> usize {
        let t = widget(addr(&TEXT_VT), &[]);
        unsafe { ((t + TEXT_LABEL) as *mut u32).write_unaligned(label) };
        set(t + TEXT_RESOLVED, 0xDEAD);
        t
    }

    fn label(t: usize) -> u32 {
        unsafe { rd_u32(t + TEXT_LABEL) }
    }

    #[test]
    fn the_attach_walk_relabels_only_the_store_row_once() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let rt = runtime(addr(&NO_MANAGER));
        let row = |label: u32| {
            let t = text(label);
            (widget(addr(&ROW_VT), &[t]), t)
        };
        let mut rows: Vec<(usize, usize)> = (0..5).map(|i| row(0x100 + i)).collect();
        rows.push(row(SETTINGS));
        let list = widget(addr(&PANEL_VT), &rows.iter().map(|r| r.0).collect::<Vec<_>>());
        let root = widget(addr(&PANEL_VT), &[widget(addr(&PANEL_VT), &[list])]);

        on_attach(&rt, root);
        let (store, store_text) = rows[STORE_INDEX];
        assert_eq!(state().widget, store);
        assert_eq!(label(store_text), LABEL);
        assert_eq!(unsafe { rd(store_text + TEXT_RESOLVED) }, 0);
        for (i, &(_, t)) in rows.iter().enumerate().filter(|&(i, _)| i != STORE_INDEX) {
            assert_ne!(label(t), LABEL, "row {i}");
        }
        // Attaching again leaves the label, and the text it resolved, alone.
        set(store_text + TEXT_RESOLVED, 0x55);
        on_attach(&rt, root);
        assert_eq!(unsafe { rd(store_text + TEXT_RESOLVED) }, 0x55);

        // A list without Settings sixth is not the pause list.
        state().widget = 0;
        let other: Vec<(usize, usize)> = (0..6).map(|i| row(0x200 + i)).collect();
        on_attach(&rt, widget(addr(&PANEL_VT), &other.iter().map(|r| r.0).collect::<Vec<_>>()));
        assert_eq!(state().widget, 0);
        assert_eq!(label(other[STORE_INDEX].1), 0x202);
    }

    #[test]
    fn the_pause_screen_reads_open_only_while_shown() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        READY.store(true, Ordering::Release);
        let screen = leak([0u8; 0x40]);
        let entries = leak([0usize; 4]);
        set(entries, 0x1234);
        unsafe { ((entries + 0x10) as *mut u32).write_unaligned(PAUSE_SCREEN) };
        set(entries + 0x18, screen);
        let manager = leak([0usize; 6]);
        set(manager + 0x20, entries);
        unsafe { ((manager + 0x28) as *mut u16).write_unaligned(2) };
        let rt = runtime(leak(manager));

        let shown = |state: u8, hidden: u16, visibility: u32| unsafe {
            ((screen + 0x34) as *mut u32).write_unaligned(visibility);
            ((screen + 0x38) as *mut u16).write_unaligned(hidden);
            ((screen + 0x3A) as *mut u8).write(state);
            is_open(&rt)
        };
        assert!(shown(2, 0, 0));
        assert!(shown(2, 0, 3));
        assert!(!shown(1, 0, 0), "in play");
        assert!(!shown(2, 1, 0), "hidden");
        assert!(!shown(2, 0, 1), "fading out");
        assert!(!is_open(&runtime(addr(&NO_MANAGER))));
        assert!(READY.load(Ordering::Acquire), "reads that work leave the hooks on");
        // A wrong pointer reads as closed instead of crashing, and turns the
        // hooks off.
        assert!(!is_open(&runtime(leak(8usize))));
        assert!(!READY.load(Ordering::Acquire));
        READY.store(true, Ordering::Release);
        assert_eq!(router_counts(8), None);
        assert!(!READY.load(Ordering::Acquire));
        READY.store(true, Ordering::Release);
        assert_eq!(event_offset(&rt, 8), None);
        assert!(!READY.load(Ordering::Acquire));
    }

    #[test]
    fn only_our_label_is_served() {
        let entry = text_entry(LABEL).expect("the label");
        let mut record = [0usize; 4];
        let get: extern "C" fn(*const TextEntry, i32, usize) -> bool =
            unsafe { std::mem::transmute(*(*(entry as *const TextEntry)).vtable.add(1)) };
        assert!(get(entry as *const TextEntry, 0, record.as_mut_ptr() as usize));
        assert_eq!(unsafe { CStr::from_ptr(record[3] as *const c_char) }, c"Alesska Menu");
        assert!(text_entry(LABEL + 1).is_none());
        assert!(text_entry(SETTINGS).is_none());
    }
}
