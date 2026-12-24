//! Live-toggleable aim assist control for retail `b99f876b` (build `1.0.2.1`,
//! preferred base `0x140000000`).
//!
//! Disables both layers of console aim assist without mutating the player's
//! saved profile targeting mode (`dword_14876688C`) or the pause-menu UI
//! override flag (`dword_146D31898`):
//!
//! 1. **Camera aim assist kill-switches** (`.data`, bit 0 disables, no write
//!    xrefs in the title): sticky aim rotational pull (`0x09E2_4F1C`), target
//!    overshoot input scaling (`0x09E2_4F1D`), and target bone magnetism
//!    (`0x09E2_4F1E`). Each address is guarded by verifying the full check
//!    sequence before touching `.data`.
//! 2. **Snap / lock-on targeting mode** (`0` = Assisted, `1` = Soft Lock,
//!    `2` = Free Aim): detours `get_ped_targeting_mode` (`0x0095_48D0`) and
//!    `get_global_targeting_mode` (`0x0095_4900`) to return `2` (Free Aim)
//!    while aim assist is disabled, calling the original functions otherwise.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::modules::gameinput::{self, LastInput};

/// The build these RVAs and verification bytes belong to.
const BUILD: &str = crate::mouselook::BUILD;
/// Targeting mode value meaning Free Aim (no lock-on snap).
const FREE_AIM: u32 = 2;

/// Built-in `.data` camera aim-assist kill-switches (bit 0 = disabled).
const STICKY_AIM_FLAG_RVA: usize = 0x09E2_4F1C;
const OVERSHOOT_FLAG_RVA: usize = 0x09E2_4F1D;
const MAGNETISM_FLAG_RVA: usize = 0x09E2_4F1E;
const CAMERA_FLAG_RVAS: [usize; 3] = [
    STICKY_AIM_FLAG_RVA,
    OVERSHOOT_FLAG_RVA,
    MAGNETISM_FLAG_RVA,
];

/// Code checks guarding the three camera kill-switches above.
const STICKY_AIM_CHECK_RVA: usize = 0x0420_4BC0;
const STICKY_AIM_CHECK_BYTES: [u8; 13] = [
    0xF6, 0x05, 0x55, 0x03, 0xC2, 0x05, 0x01, 0x0F, 0x94, 0xC0, 0x20, 0xC8, 0xC3,
];
const OVERSHOOT_CHECK_RVA: usize = 0x0422_B580;
const OVERSHOOT_CHECK_BYTES: [u8; 13] = [
    0xF6, 0x05, 0x96, 0x99, 0xBF, 0x05, 0x01, 0x0F, 0x94, 0xC0, 0x20, 0xC8, 0xC3,
];
const MAGNETISM_CHECK_RVA: usize = 0x0420_96D0;
const MAGNETISM_CHECK_BYTES: [u8; 14] = [
    0xF6, 0x05, 0x47, 0xB8, 0xC1, 0x05, 0x01, 0x0F, 0x94, 0xC0, 0x20, 0xC8, 0x3C, 0x01,
];

/// Targeting-mode getters detoured to return [`FREE_AIM`] when disabled.
const GET_PED_TARGETING_MODE_RVA: usize = 0x0095_48D0;
const GET_PED_TARGETING_MODE_PROLOGUE: [u8; 5] = [0x56, 0x48, 0x83, 0xEC, 0x20];
const GET_GLOBAL_TARGETING_MODE_RVA: usize = 0x0095_4900;
const GET_GLOBAL_TARGETING_MODE_PROLOGUE: [u8; 6] = [0x8B, 0x0D, 0x92, 0xCF, 0x3D, 0x06];

#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AimAssistMode {
    /// Always disable snap lock-on and camera aim assist (Free Aim for M&K and controller).
    Off = 0,
    /// Disable snap lock-on and camera aim assist on M&K; restore stock aim assist on controller.
    #[default]
    Auto = 1,
    /// Keep the title's built-in targeting mode and camera aim assist untouched.
    Stock = 2,
}

impl AimAssistMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::Auto, Self::Stock];

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" | "no" | "disabled" | "free" | "freeaim" => Some(Self::Off),
            "auto" | "mnk" | "kbm" | "mouse" => Some(Self::Auto),
            "1" | "on" | "true" | "yes" | "stock" | "default" => Some(Self::Stock),
            _ => None,
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Off,
            1 => Self::Auto,
            _ => Self::Stock,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Auto => "auto",
            Self::Stock => "stock",
        }
    }
}

static BASE: AtomicUsize = AtomicUsize::new(0);
static MODE: AtomicU8 = AtomicU8::new(AimAssistMode::Stock as u8);
static CAMERA_FLAGS_OK: AtomicBool = AtomicBool::new(false);
static HOOKED_TARGETING: AtomicBool = AtomicBool::new(false);
/// Serializes `.data` kill-switch transitions across `vodka-raw-mouse`, WndProc,
/// GameInput poll, and F10 edits: `0 = unapplied`, `1 = stock`, `2 = disabled`.
static SYNC_STATE: Mutex<u8> = Mutex::new(0);
/// Valid `LARP_AIM_ASSIST` environment override captured at startup, locking the mode for this run.
static ENV_OVERRIDE: OnceLock<(String, AimAssistMode)> = OnceLock::new();
static ORIG_PED_TARGETING: AtomicUsize = AtomicUsize::new(0);
static ORIG_GLOBAL_TARGETING: AtomicUsize = AtomicUsize::new(0);

#[inline]
fn should_disable(mode: AimAssistMode, last: Option<LastInput>) -> bool {
    match mode {
        AimAssistMode::Off => true,
        AimAssistMode::Stock => false,
        AimAssistMode::Auto => last == Some(LastInput::KeyboardMouse),
    }
}

/// True when either the camera kill-switches or the targeting-mode detours are active.
pub fn installed() -> bool {
    CAMERA_FLAGS_OK.load(Ordering::Acquire) || HOOKED_TARGETING.load(Ordering::Acquire)
}

/// Active runtime aim assist mode.
pub fn mode() -> AimAssistMode {
    AimAssistMode::from_u8(MODE.load(Ordering::Acquire))
}

/// When `LARP_AIM_ASSIST` locked the mode at startup, returns `(raw_value, mode)`.
pub fn env_override() -> Option<(&'static str, AimAssistMode)> {
    ENV_OVERRIDE.get().map(|(raw, mode)| (raw.as_str(), *mode))
}

/// Updates the live aim assist mode and immediately syncs the title's `.data` flags.
/// Ignored when `LARP_AIM_ASSIST` locked the mode for this run.
pub fn set_mode(mode: AimAssistMode) {
    if ENV_OVERRIDE.get().is_some() {
        return;
    }
    MODE.store(mode as u8, Ordering::Release);
    sync();
}

/// Re-applies camera aim-assist kill-switches for the current mode and last input device.
pub fn sync() {
    let base = BASE.load(Ordering::Acquire);
    if base == 0 || !CAMERA_FLAGS_OK.load(Ordering::Acquire) {
        return;
    }
    let mut applied = SYNC_STATE.lock().unwrap_or_else(|e| e.into_inner());
    let mode = mode();
    let last = gameinput::last_input();
    let ptrs = CAMERA_FLAG_RVAS.map(|rva| (base + rva) as *mut u8);
    // SAFETY: `BASE` is set only for the mapped image of [`BUILD`] and all
    // three check functions referencing these `.data` bytes matched.
    if unsafe { sync_camera_flags_at(ptrs, mode, last, &mut applied) } {
        tracing::debug!(
            disabled = should_disable(mode, last),
            mode = mode.as_str(),
            ?last,
            "aim assist: updated camera assist flags"
        );
    }
}

/// Updates `ptrs` only when the target disabled state differs from `*applied`.
/// Returns `true` if the flags were written.
///
/// # Safety
/// Every pointer in `ptrs` must point to a valid, writable, 1-byte-aligned kill-switch flag.
unsafe fn sync_camera_flags_at(
    ptrs: [*mut u8; 3],
    mode: AimAssistMode,
    last: Option<LastInput>,
    applied: &mut u8,
) -> bool {
    let disabled = should_disable(mode, last);
    let state = if disabled { 2u8 } else { 1u8 };
    if *applied == state {
        return false;
    }
    for ptr in ptrs {
        // SAFETY: forwarded from caller.
        unsafe { apply_camera_flag(ptr, disabled) };
    }
    *applied = state;
    true
}

/// Sets or clears bit 0 of a camera aim-assist kill-switch byte while preserving upper bits.
///
/// # Safety
/// `ptr` must point to a valid, writable, 1-byte-aligned kill-switch flag.
unsafe fn apply_camera_flag(ptr: *mut u8, disabled: bool) {
    // SAFETY: forwarded from caller; `u8` has alignment 1 and no invalid bit patterns.
    let flag = unsafe { AtomicU8::from_ptr(ptr) };
    if disabled {
        flag.fetch_or(1, Ordering::Release);
    } else {
        flag.fetch_and(!1, Ordering::Release);
    }
}

unsafe extern "win64" fn get_ped_targeting_mode_hook(ped: u64) -> u32 {
    let mode = AimAssistMode::from_u8(MODE.load(Ordering::Acquire));
    if should_disable(mode, gameinput::last_input()) {
        return FREE_AIM;
    }
    let orig = ORIG_PED_TARGETING.load(Ordering::Acquire);
    if orig == 0 {
        return FREE_AIM;
    }
    // SAFETY: `orig` holds the relocated original entry of `sub_1409548D0`.
    let f: unsafe extern "win64" fn(u64) -> u32 = unsafe { std::mem::transmute(orig) };
    // SAFETY: forwarded with the title's original `ped` argument.
    unsafe { f(ped) }
}

unsafe extern "win64" fn get_global_targeting_mode_hook() -> u32 {
    let mode = AimAssistMode::from_u8(MODE.load(Ordering::Acquire));
    if should_disable(mode, gameinput::last_input()) {
        return FREE_AIM;
    }
    let orig = ORIG_GLOBAL_TARGETING.load(Ordering::Acquire);
    if orig == 0 {
        return FREE_AIM;
    }
    // SAFETY: `orig` holds the relocated original entry of `sub_140954900`.
    let f: unsafe extern "win64" fn() -> u32 = unsafe { std::mem::transmute(orig) };
    // SAFETY: forwarded to the title's original zero-argument targeting-mode getter.
    unsafe { f() }
}

/// Checks whether the mapped title image at `base` matches `expected` bytes at `rva`.
///
/// # Safety
/// `base + rva` must be readable for `expected.len()` bytes inside the mapped image.
unsafe fn matches_bytes(base: usize, rva: usize, expected: &[u8]) -> bool {
    // SAFETY: caller guarantees the mapped image spans `base + rva .. + expected.len()`.
    unsafe { std::slice::from_raw_parts((base + rva) as *const u8, expected.len()) == expected }
}

/// Resolves `(initial_mode, valid_env_override, invalid_env_text)`.
/// Precedence: valid `LARP_AIM_ASSIST` -> `bindings.ini` `AimAssist` -> `Stock`.
fn resolve_initial_mode(
    env_val: Option<&str>,
    bindings_mode: Option<AimAssistMode>,
) -> (AimAssistMode, Option<(String, AimAssistMode)>, Option<String>) {
    let mut invalid_env = None;
    if let Some(raw) = env_val.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(parsed) = AimAssistMode::parse(raw) {
            return (parsed, Some((raw.to_owned(), parsed)), None);
        }
        invalid_env = Some(raw.to_owned());
    }
    (bindings_mode.unwrap_or(AimAssistMode::Stock), None, invalid_env)
}

/// Installs aim assist kill-switches and targeting-mode detours for `blake3_hex`
/// before any title thread starts.
///
/// Mode precedence: `LARP_AIM_ASSIST` env var -> `bindings.ini` `AimAssist` ->
/// `Stock` (when mouse & keyboard bindings are disabled).
pub fn install_for(blake3_hex: &str, base: usize) {
    let env_raw = std::env::var("LARP_AIM_ASSIST").ok();
    let bindings_mode = gameinput::aim_settings().map(|aim| aim.aim_assist);
    let (initial_mode, env_override, invalid_env) =
        resolve_initial_mode(env_raw.as_deref(), bindings_mode);
    if let Some(bad) = invalid_env {
        tracing::warn!(
            value = bad,
            "aim assist: ignoring invalid LARP_AIM_ASSIST (expected auto, off, or stock)"
        );
    }
    if let Some(ov) = env_override {
        let _ = ENV_OVERRIDE.set(ov);
    }
    MODE.store(initial_mode as u8, Ordering::Release);
    if blake3_hex != BUILD {
        tracing::info!(
            mode = initial_mode.as_str(),
            "aim assist: not for this build, leaving stock behavior untouched"
        );
        return;
    }
    BASE.store(base, Ordering::Release);

    // SAFETY: `base` is the mapped title image of [`BUILD`], before title threads run.
    let (sticky_ok, overshoot_ok, magnetism_ok) = unsafe {
        (
            matches_bytes(base, STICKY_AIM_CHECK_RVA, &STICKY_AIM_CHECK_BYTES),
            matches_bytes(base, OVERSHOOT_CHECK_RVA, &OVERSHOOT_CHECK_BYTES),
            matches_bytes(base, MAGNETISM_CHECK_RVA, &MAGNETISM_CHECK_BYTES),
        )
    };
    let camera_flags = sticky_ok && overshoot_ok && magnetism_ok;
    if camera_flags {
        CAMERA_FLAGS_OK.store(true, Ordering::Release);
    } else {
        tracing::warn!(
            sticky_ok,
            overshoot_ok,
            magnetism_ok,
            "aim assist: camera kill-switch check bytes did not match; skipping .data writes"
        );
    }

    // SAFETY: `base` is the mapped image of [`BUILD`] before title threads start;
    // `larp_loader::detour` verifies each displaced byte sequence before patching.
    let ped_ok = match unsafe {
        larp_loader::detour(
            base + GET_PED_TARGETING_MODE_RVA,
            &GET_PED_TARGETING_MODE_PROLOGUE,
            &[],
            get_ped_targeting_mode_hook as *const () as usize,
            &ORIG_PED_TARGETING,
        )
    } {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!(error = %e, "aim assist: ped targeting mode detour failed");
            false
        }
    };
    // SAFETY: as above; offset `2` is the RIP-relative disp32 of `mov ecx, cs:dword_146D31898`.
    let global_ok = match unsafe {
        larp_loader::detour(
            base + GET_GLOBAL_TARGETING_MODE_RVA,
            &GET_GLOBAL_TARGETING_MODE_PROLOGUE,
            &[2],
            get_global_targeting_mode_hook as *const () as usize,
            &ORIG_GLOBAL_TARGETING,
        )
    } {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!(error = %e, "aim assist: global targeting mode detour failed");
            false
        }
    };
    let targeting_hooks = ped_ok && global_ok;
    HOOKED_TARGETING.store(targeting_hooks, Ordering::Release);

    sync();
    tracing::info!(
        mode = initial_mode.as_str(),
        camera_flags,
        targeting_hooks,
        "aim assist: installed"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aim_assist_mode_parse_from_u8_and_as_str_roundtrip() {
        for mode in AimAssistMode::ALL {
            assert_eq!(AimAssistMode::from_u8(mode as u8), mode);
            assert_eq!(AimAssistMode::parse(mode.as_str()), Some(mode));
        }
        assert_eq!(AimAssistMode::from_u8(99), AimAssistMode::Stock);
        for s in ["0", "off", "OFF", "false", "no", "disabled", "free", "freeaim"] {
            assert_eq!(AimAssistMode::parse(s), Some(AimAssistMode::Off), "{s}");
        }
        for s in ["auto", "AUTO", "mnk", "kbm", "mouse"] {
            assert_eq!(AimAssistMode::parse(s), Some(AimAssistMode::Auto), "{s}");
        }
        for s in ["1", "on", "true", "yes", "stock", "default"] {
            assert_eq!(AimAssistMode::parse(s), Some(AimAssistMode::Stock), "{s}");
        }
        assert_eq!(AimAssistMode::parse("invalid"), None);
    }

    #[test]
    fn should_disable_truth_table() {
        let devices = [
            None,
            Some(LastInput::KeyboardMouse),
            Some(LastInput::Pad),
            Some(LastInput::PlayStationPad),
        ];
        for last in devices {
            assert!(should_disable(AimAssistMode::Off, last), "Off with {last:?}");
            assert!(!should_disable(AimAssistMode::Stock, last), "Stock with {last:?}");
            assert_eq!(
                should_disable(AimAssistMode::Auto, last),
                last == Some(LastInput::KeyboardMouse),
                "Auto with {last:?}"
            );
        }
    }

    #[test]
    fn apply_camera_flag_toggles_only_bit_zero() {
        let mut flags = [0xA0u8, 0x00u8, 0xFEu8];
        for f in &mut flags {
            // SAFETY: valid writable local byte.
            unsafe { apply_camera_flag(f as *mut u8, true) };
        }
        assert_eq!(flags, [0xA1, 0x01, 0xFF]);
        for f in &mut flags {
            // SAFETY: valid writable local byte.
            unsafe { apply_camera_flag(f as *mut u8, false) };
        }
        assert_eq!(flags, [0xA0, 0x00, 0xFE]);
    }

    #[test]
    fn resolve_initial_mode_env_precedence_and_invalid_fallback() {
        assert_eq!(
            resolve_initial_mode(Some(" off "), Some(AimAssistMode::Stock)),
            (AimAssistMode::Off, Some(("off".to_owned(), AimAssistMode::Off)), None)
        );
        assert_eq!(
            resolve_initial_mode(Some("bogus"), Some(AimAssistMode::Auto)),
            (AimAssistMode::Auto, None, Some("bogus".to_owned()))
        );
        assert_eq!(
            resolve_initial_mode(Some("bogus"), None),
            (AimAssistMode::Stock, None, Some("bogus".to_owned()))
        );
        assert_eq!(
            resolve_initial_mode(Some("   "), Some(AimAssistMode::Off)),
            (AimAssistMode::Off, None, None)
        );
        assert_eq!(
            resolve_initial_mode(None, Some(AimAssistMode::Auto)),
            (AimAssistMode::Auto, None, None)
        );
        assert_eq!(resolve_initial_mode(None, None), (AimAssistMode::Stock, None, None));
    }

    #[test]
    fn sync_camera_flags_at_transitions_and_is_idempotent() {
        let mut flags = [0xA0u8, 0x00u8, 0xFEu8];
        let mut applied = 0u8;
        let ptrs = [
            std::ptr::addr_of_mut!(flags[0]),
            std::ptr::addr_of_mut!(flags[1]),
            std::ptr::addr_of_mut!(flags[2]),
        ];
        // SAFETY: `ptrs` point to three distinct writable local bytes in `flags`.
        unsafe {
            assert!(sync_camera_flags_at(ptrs, AimAssistMode::Stock, None, &mut applied));
            assert_eq!(flags, [0xA0, 0x00, 0xFE]);
            assert_eq!(applied, 1);

            assert!(sync_camera_flags_at(ptrs, AimAssistMode::Off, None, &mut applied));
            assert_eq!(flags, [0xA1, 0x01, 0xFF]);
            assert_eq!(applied, 2);

            assert!(!sync_camera_flags_at(ptrs, AimAssistMode::Off, Some(LastInput::Pad), &mut applied));
            assert_eq!(flags, [0xA1, 0x01, 0xFF]);

            assert!(sync_camera_flags_at(ptrs, AimAssistMode::Auto, None, &mut applied));
            assert_eq!(flags, [0xA0, 0x00, 0xFE]);
            assert_eq!(applied, 1);

            assert!(sync_camera_flags_at(
                ptrs,
                AimAssistMode::Auto,
                Some(LastInput::KeyboardMouse),
                &mut applied
            ));
            assert_eq!(flags, [0xA1, 0x01, 0xFF]);
            assert!(!sync_camera_flags_at(
                ptrs,
                AimAssistMode::Auto,
                Some(LastInput::KeyboardMouse),
                &mut applied
            ));

            assert!(sync_camera_flags_at(
                ptrs,
                AimAssistMode::Auto,
                Some(LastInput::Pad),
                &mut applied
            ));
            assert_eq!(flags, [0xA0, 0x00, 0xFE]);
            assert!(!sync_camera_flags_at(
                ptrs,
                AimAssistMode::Auto,
                Some(LastInput::PlayStationPad),
                &mut applied
            ));
        }
    }
}
