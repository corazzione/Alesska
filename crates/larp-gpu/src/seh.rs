//! Runs a closure inside the SEH frame of `d3d12ma/seh_guard.c`, so an
//! access violation in it (reading title memory whose layout another build
//! may have moved) is caught instead of ending the process.

#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
struct SehFault {
    code: u32,
    access_kind: u32,
    address: u64,
    access_address: u64,
}

#[cfg(windows)]
unsafe extern "C" {
    fn larp_seh_call(
        f: unsafe extern "C" fn(*mut std::ffi::c_void),
        ctx: *mut std::ffi::c_void,
        fault: *mut SehFault,
    ) -> i32;
}

/// `f()`, or `None` when it faulted. On a fault nothing of `f`'s frames is
/// dropped, so values captured or created by `f` are not cleaned up.
///
/// # Safety
/// `f` must not hold locks or own values that require cleanup while it can
/// fault, and must not unwind across the SEH trampoline.
pub unsafe fn guard<R, F: FnOnce() -> R>(f: F) -> Option<R> {
    #[cfg(windows)]
    {
        struct Ctx<F, R> {
            func: Option<F>,
            result: Option<R>,
        }
        unsafe extern "C" fn trampoline<F: FnOnce() -> R, R>(raw: *mut std::ffi::c_void) {
            // SAFETY: `raw` points to the live `Ctx` on `guard`'s stack.
            let ctx = unsafe { &mut *raw.cast::<Ctx<F, R>>() };
            if let Some(func) = ctx.func.take() {
                ctx.result = Some(func());
            }
        }
        let mut ctx = Ctx { func: Some(f), result: None };
        let mut fault = SehFault::default();
        // SAFETY: `trampoline` runs synchronously inside `larp_seh_call`'s `__try`
        // with a pointer to `ctx`, which outlives the call.
        let ok = unsafe { larp_seh_call(trampoline::<F, R>, (&raw mut ctx).cast(), &raw mut fault) };
        if ok != 0 { ctx.result } else { None }
    }
    #[cfg(not(windows))]
    {
        Some(f())
    }
}

// Without MSVC the C side has no `__try`, so the deliberate fault would end the run.
#[cfg(all(test, target_env = "msvc"))]
mod tests {
    #[test]
    fn a_fault_is_caught_and_a_value_returned() {
        // SAFETY: this closure holds no resources and cannot fault.
        assert_eq!(unsafe { super::guard(|| 7) }, Some(7));
        // SAFETY: the read faults on purpose, inside the guard.
        assert_eq!(unsafe { super::guard(|| std::ptr::read_volatile(std::ptr::dangling::<u64>())) }, None);
    }
}
