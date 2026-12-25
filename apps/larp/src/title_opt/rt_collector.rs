//! Bounded cache-line lookahead for Scarlett's serial RT scene collector.

use super::verify_image_spans;

const SELECT_RVA: usize = 0x0326_26dd;
const INDEX_RVA: usize = 0x0326_26fb;
const SITE: usize = 0x0326_2703;
const INDEX_LOAD: [u8; 8] = [
    0x4c, 0x8d, 0x34, 0x52, // lea r14, [rdx + rdx*2]
    0x4a, 0x8b, 0x0c, 0xf7, // mov rcx, [rdi + r14*8]
];
const LOOKAHEAD: usize = 4;
const RECORD_BYTES: usize = 24;

// Fingerprint the count initialization, segment selection and loop back edge.
// These are also protected by the retail title hash at install.
const COUNTS: [u8; 16] = [
    0x8b, 0xae, 0xac, 0, 0, 0, // mov ebp, [rsi + 0xac]
    0x44, 0x8b, 0xbe, 0x9c, 0, 0, 0, // mov r15d, [rsi + 0x9c]
    0x41, 0x01, 0xef, // add r15d, ebp
];
const SELECT: [u8; 30] = [
    0x31, 0xc0, 0x41, 0x39, 0xed, 0x89, 0xe9, 0x44, 0x89, 0xea, 0x0f, 0x92, 0xc0, 0x41, 0x0f, 0x42,
    0xca, 0xc1, 0xe0, 0x04, 0x29, 0xca, 0x48, 0x8b, 0xbc, 0x06, 0xa0, 0, 0, 0,
];
const ADVANCE: [u8; 12] = [
    0x41, 0xff, 0xc5, // inc r13d
    0x45, 0x39, 0xfd, // cmp r13d, r15d
    0x0f, 0x85, 0xd6, 0xfd, 0xff, 0xff, // jne 0x32626dd
];
const ORIGINAL: [u8; 11] = [
    0x48, 0x89, 0x8c, 0x24, 0xa0, 0, 0, 0, // mov [rsp + 0xa0], rcx
    0x48, 0x85, 0xc9, // test rcx, rcx
];

// At SITE, RDI is the current segment's array, EDX its local index,
// EBP the first segment's count and R15D the combined count. EAX is 0
// for segment two or 16 for segment one.
//
// Keep the original record lookup at INDEX_RVA, including its fault site.
// Replay the stack store first. CALL reserves eight bytes for its return,
// so the original [RSP + 0xa0] destination is [RSP + 0xa8] in this stub.
// Use the actual local index EDX for the bounds check. RCX is restored
// from the just-written stack slot before the original TEST. The hint
// dereferences no record or entity pointer.
//
// The copied stub has only internal, relative branches.
core::arch::global_asm!(
    r"
    .text
    .globl larp_rt_collector_prefetch_begin
    .globl larp_rt_collector_prefetch_end
larp_rt_collector_prefetch_begin:
    mov [rsp + 0xa8], rcx
    mov ecx, r15d
    sub ecx, ebp
    test eax, eax
    cmovne ecx, ebp
    sub ecx, edx
    jbe 2f
    cmp ecx, {lookahead}
    jbe 2f
    prefetcht0 [rdi + r14*8 + {lookahead_bytes}]
    mov rcx, [rdi + r14*8 + {lookahead_bytes}]
    test rcx, rcx
    jz 2f
    prefetcht0 [rcx]
    prefetcht0 [rcx + 0xc0]
    prefetcht0 [rcx + 0x138]
2:
    mov rcx, [rsp + 0xa8]
    test rcx, rcx
    ret
larp_rt_collector_prefetch_end:
    ",
    lookahead = const LOOKAHEAD,
    lookahead_bytes = const LOOKAHEAD * RECORD_BYTES,
);

unsafe extern "C" {
    static larp_rt_collector_prefetch_begin: u8;
    static larp_rt_collector_prefetch_end: u8;
    static larp_rt_collector_prefetch_v2_begin: u8;
    static larp_rt_collector_prefetch_v2_end: u8;
    static larp_rt_rbp_warm_begin: u8;
    static larp_rt_rbp_warm_end: u8;
    static larp_rt_rbp_loop_begin: u8;
    static larp_rt_rbp_loop_end: u8;
    static larp_rt_emit_prefetchw_begin: u8;
    static larp_rt_emit_prefetchw_end: u8;
}

// Patch A: inline trivial `0x4ee1290` (`mov eax, [rip + 0x28cd1fe]; ret`) inside the
// 116-byte (`0x74`) AVX2 copy loop at `0x0029_26B0` and prefetch 4 structs ahead.
const PATCH_A_GUARD_RVA: usize = 0x04EE_1290;
const PATCH_A_GUARD_BYTES: [u8; 7] = [0x8B, 0x05, 0xFE, 0xD1, 0x8C, 0x02, 0xC3];
const PATCH_A_RVA: usize = 0x0029_26B0;
const PATCH_A_EXPECTED: [u8; 16] = [
    0x48, 0x83, 0xEC, 0x20, 0xC5, 0xF8, 0x77, 0xE8, 0xD4, 0xEB, 0xC4, 0x04, 0x48, 0x83, 0xC4, 0x20,
];
const PATCH_A_BYTES: [u8; 16] = [
    0x8B, 0x05, 0xDE, 0xBD, 0x51, 0x07, // mov eax, dword ptr [rip + 0x0751bdde] -> 0x1477ae494
    0x41, 0x0F, 0x18, 0x8F, 0xD0, 0x01, 0x00, 0x00, // prefetcht0 [r15 + 0x1d0]
    0x66, 0x90, // nop2
];

// Patch B1/B2: prefetch `#1` inner 64B array (`rbp`, 104/600 samples = 17.3%).
// `0x32642df` jumps directly to `0x32644fb`: mov rbp, [rax]; mov rax, [rdx]; mov rcx, rdx.
const PATCH_B1_RVA: usize = 0x0326_44FB;
const PATCH_B1_EXPECTED: [u8; 9] = [0x48, 0x8B, 0x28, 0x48, 0x8B, 0x02, 0x48, 0x89, 0xD1];
const PATCH_B2_RVA: usize = 0x0326_48E1;
const PATCH_B2_EXPECTED: [u8; 11] = [0xC5, 0xF8, 0x28, 0x45, 0x20, 0xC4, 0xE2, 0x79, 0x18, 0x4D, 0x1C];

// Patch D: write-allocate prefetch for `#5` emit buffer (`0x04E9_3CC8`, 19/600 samples = 3.2%).
const PATCH_D_RVA: usize = 0x04E9_3CC8;
const PATCH_D_EXPECTED: [u8; 11] = [0x4B, 0x8D, 0x34, 0x5B, 0x48, 0xC1, 0xE6, 0x05, 0x48, 0x01, 0xC6];

core::arch::global_asm!(
    r"
    .text
    .globl larp_rt_collector_prefetch_v2_begin
    .globl larp_rt_collector_prefetch_v2_end
larp_rt_collector_prefetch_v2_begin:
    mov [rsp + 0xa8], rcx
    mov ecx, r15d
    sub ecx, ebp
    test eax, eax
    cmovne ecx, ebp
    sub ecx, edx
    jbe 3f
    cmp ecx, {lookahead}
    jbe 1f
    prefetcht0 [rdi + r14*8 + {lookahead_bytes}]
    mov rcx, [rdi + r14*8 + {lookahead_bytes}]
    cmp rcx, 0x10000
    jb 1f
    prefetcht0 [rcx]
    prefetcht0 [rcx + 0xc0]
    prefetcht0 [rcx + 0x138]
    prefetcht0 [rcx + 0x2a8]
1:
    mov ecx, r15d
    sub ecx, ebp
    test eax, eax
    cmovne ecx, ebp
    sub ecx, edx
    jbe 3f
    cmp ecx, 3
    jbe 2f
    mov rcx, [rdi + r14*8 + {hop2_bytes}]
    cmp rcx, 0x10000
    jb 2f
    mov rcx, [rcx + 0x08]
    cmp rcx, 0x10000
    jb 2f
    prefetcht0 [rcx + 0x50]
2:
    mov ecx, r15d
    sub ecx, ebp
    test eax, eax
    cmovne ecx, ebp
    sub ecx, edx
    jbe 3f
    cmp ecx, 2
    jbe 3f
    mov rcx, [rdi + r14*8 + {hop3_bytes}]
    cmp rcx, 0x10000
    jb 3f
    mov rcx, [rcx + 0x08]
    cmp rcx, 0x10000
    jb 3f
    mov rcx, [rcx + 0x50]
    cmp rcx, 0x10000
    jb 3f
    prefetcht0 [rcx]
3:
    mov rcx, [rsp + 0xa8]
    test rcx, rcx
    ret
larp_rt_collector_prefetch_v2_end:

    .globl larp_rt_rbp_warm_begin
    .globl larp_rt_rbp_warm_end
larp_rt_rbp_warm_begin:
    mov rbp, [rax]
    mov rax, [rdx]
    mov rcx, rdx
    prefetcht0 [rbp]
    prefetcht0 [rbp + 0x40]
    prefetcht0 [rbp + 0x80]
    prefetcht0 [rbp + 0xc0]
    prefetcht0 [rbp + 0x100]
    prefetcht0 [rbp + 0x140]
    ret
larp_rt_rbp_warm_end:

    .globl larp_rt_rbp_loop_begin
    .globl larp_rt_rbp_loop_end
larp_rt_rbp_loop_begin:
    prefetcht0 [rbp + 0x100]
    prefetcht0 [rbp + 0x140]
    vmovaps xmm0, [rbp + 0x20]
    vbroadcastss xmm1, [rbp + 0x1c]
    ret
larp_rt_rbp_loop_end:

    .globl larp_rt_emit_prefetchw_begin
    .globl larp_rt_emit_prefetchw_end
larp_rt_emit_prefetchw_begin:
    lea rsi, [r11 + r11*2]
    shl rsi, 5
    add rsi, rax
    prefetchw [rsi + 0x180]
    ret
larp_rt_emit_prefetchw_end:
    ",
    lookahead = const LOOKAHEAD,
    lookahead_bytes = const LOOKAHEAD * RECORD_BYTES,
    hop2_bytes = const 3 * RECORD_BYTES,
    hop3_bytes = const 2 * RECORD_BYTES,
);

fn stub() -> &'static [u8] {
    let begin = &raw const larp_rt_collector_prefetch_begin;
    let end = &raw const larp_rt_collector_prefetch_end;
    // SAFETY: both symbols delimit the single immutable assembly routine above.
    unsafe { std::slice::from_raw_parts(begin, end.addr() - begin.addr()) }
}

fn stub_v2() -> &'static [u8] {
    let begin = &raw const larp_rt_collector_prefetch_v2_begin;
    let end = &raw const larp_rt_collector_prefetch_v2_end;
    unsafe { std::slice::from_raw_parts(begin, end.addr() - begin.addr()) }
}

fn stub_rbp_warm() -> &'static [u8] {
    let begin = &raw const larp_rt_rbp_warm_begin;
    let end = &raw const larp_rt_rbp_warm_end;
    unsafe { std::slice::from_raw_parts(begin, end.addr() - begin.addr()) }
}

fn stub_rbp_loop() -> &'static [u8] {
    let begin = &raw const larp_rt_rbp_loop_begin;
    let end = &raw const larp_rt_rbp_loop_end;
    unsafe { std::slice::from_raw_parts(begin, end.addr() - begin.addr()) }
}

fn stub_emit_prefetchw() -> &'static [u8] {
    let begin = &raw const larp_rt_emit_prefetchw_begin;
    let end = &raw const larp_rt_emit_prefetchw_end;
    unsafe { std::slice::from_raw_parts(begin, end.addr() - begin.addr()) }
}

fn verify_loop(base: usize, info: &larp_pe::ImageInfo) -> Result<(), String> {
    let guards: [(usize, &[u8]); 5] = [
        (0x0326_25eb, &COUNTS),
        (SELECT_RVA, &SELECT),
        (INDEX_RVA, &INDEX_LOAD),
        (SITE, &ORIGINAL),
        (0x0326_28fb, &ADVANCE),
    ];
    for (rva, expected) in guards {
        if !info.sections.iter().any(|section| {
            section.characteristics & 0x2000_0000 != 0
                && rva >= section.rva as usize
                && rva + expected.len() <= section.rva as usize + section.virtual_size as usize
        }) {
            return Err(format!("guard at {rva:#x} outside executable image"));
        }
        // SAFETY: checked executable section of the matching mapped image.
        let actual =
            unsafe { std::slice::from_raw_parts((base + rva) as *const u8, expected.len()) };
        if actual != expected {
            return Err(format!("loop bytes changed at {rva:#x}"));
        }
    }

    let mut spans = [(SELECT_RVA as u64, (SITE + ORIGINAL.len()) as u64, None)];
    verify_image_spans(base, info, &mut spans)
}

pub(super) fn install(base: usize, info: &larp_pe::ImageInfo) {
    if let Err(e) = verify_loop(base, info) {
        tracing::warn!("RT collector prefetch skipped: {e}");
        return;
    }
    // SAFETY: the caller verified the retail title hash, and the displaced
    // instructions are checked again by call_stub before the title runs.
    match unsafe { larp_loader::call_stub(base + SITE, &ORIGINAL, stub()) } {
        Ok(()) => tracing::info!(
            lookahead = LOOKAHEAD,
            "RT collector prefetch installed (LARP_RT_COLLECTOR_PREFETCH=1)"
        ),
        Err(e) => tracing::warn!("RT collector prefetch skipped: {e}"),
    }
}

fn verify_exact_span(base: usize, info: &larp_pe::ImageInfo, rva: usize, expected: &[u8]) -> Result<(), String> {
    if !info.sections.iter().any(|section| {
        section.characteristics & 0x2000_0000 != 0
            && rva >= section.rva as usize
            && rva + expected.len() <= section.rva as usize + section.virtual_size as usize
    }) {
        return Err(format!("site {rva:#x} outside executable image"));
    }
    // SAFETY: checked executable section of the matching mapped image.
    let actual = unsafe { std::slice::from_raw_parts((base + rva) as *const u8, expected.len()) };
    if actual != expected {
        return Err(format!("bytes changed at {rva:#x}"));
    }
    let mut spans = [(rva as u64, (rva + expected.len()) as u64, None)];
    verify_image_spans(base, info, &mut spans)
}

pub(super) fn install_v2(base: usize, info: &larp_pe::ImageInfo) {
    // Patch C: 3-stage +4/+3/+2 chase-prefetch inside `0x3262703`.
    let mut patch_c_ok = false;
    if let Err(e) = verify_loop(base, info) {
        tracing::warn!("RT collector v2 Patch C skipped: {e}");
    } else {
        match unsafe { larp_loader::call_stub(base + SITE, &ORIGINAL, stub_v2()) } {
            Ok(()) => patch_c_ok = true,
            Err(e) => tracing::warn!("RT collector v2 Patch C skipped: {e}"),
        }
    }

    // Patch A: inline `0x4ee1290` + prefetch `[r15 + 0x1d0]` at `0x0029_26B0`.
    let mut patch_a_ok = false;
    match verify_exact_span(base, info, PATCH_A_GUARD_RVA, &PATCH_A_GUARD_BYTES)
        .and_then(|()| verify_exact_span(base, info, PATCH_A_RVA, &PATCH_A_EXPECTED))
    {
        Ok(()) => match unsafe { larp_loader::patch(base + PATCH_A_RVA, &PATCH_A_EXPECTED, &PATCH_A_BYTES) } {
            Ok(()) => patch_a_ok = true,
            Err(e) => tracing::warn!("RT collector v2 Patch A failed: {e}"),
        },
        Err(e) => tracing::warn!("RT collector v2 Patch A skipped: {e}"),
    }

    // Patch B1/B2: prefetch `#1` inner 64B array (`rbp`) at `0x0326_44FB` and `0x0326_48E1`.
    let mut patch_b1_ok = false;
    match verify_exact_span(base, info, PATCH_B1_RVA, &PATCH_B1_EXPECTED) {
        Ok(()) => match unsafe { larp_loader::call_stub(base + PATCH_B1_RVA, &PATCH_B1_EXPECTED, stub_rbp_warm()) } {
            Ok(()) => patch_b1_ok = true,
            Err(e) => tracing::warn!("RT collector v2 Patch B1 failed: {e}"),
        },
        Err(e) => tracing::warn!("RT collector v2 Patch B1 skipped: {e}"),
    }
    let mut patch_b2_ok = false;
    match verify_exact_span(base, info, PATCH_B2_RVA, &PATCH_B2_EXPECTED) {
        Ok(()) => match unsafe { larp_loader::call_stub(base + PATCH_B2_RVA, &PATCH_B2_EXPECTED, stub_rbp_loop()) } {
            Ok(()) => patch_b2_ok = true,
            Err(e) => tracing::warn!("RT collector v2 Patch B2 failed: {e}"),
        },
        Err(e) => tracing::warn!("RT collector v2 Patch B2 skipped: {e}"),
    }

    // Patch D: `prefetchw [rsi + 0x180]` inside `#5` emit buffer at `0x04E9_3CC8`.
    let mut patch_d_ok = false;
    match verify_exact_span(base, info, PATCH_D_RVA, &PATCH_D_EXPECTED) {
        Ok(()) => match unsafe { larp_loader::call_stub(base + PATCH_D_RVA, &PATCH_D_EXPECTED, stub_emit_prefetchw()) } {
            Ok(()) => patch_d_ok = true,
            Err(e) => tracing::warn!("RT collector v2 Patch D failed: {e}"),
        },
        Err(e) => tracing::warn!("RT collector v2 Patch D skipped: {e}"),
    }

    tracing::info!(
        patch_a = patch_a_ok,
        patch_b1 = patch_b1_ok,
        patch_b2 = patch_b2_ok,
        patch_c = patch_c_ok,
        patch_d = patch_d_ok,
        "RT collector v2 installed (LARP_RT_COLLECTOR_V2=1)"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::c_void;
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_READWRITE, VirtualAlloc,
        VirtualFree, VirtualProtect,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    #[repr(C)]
    struct Inputs {
        records: *const [u64; 3],
        index: u32,
        global: u32,
        first: u32,
        total: u32,
        selector: u32,
        vector: [u8; 32],
        poison: u64,
    }

    #[derive(Default, Debug, PartialEq, Eq)]
    #[repr(C)]
    struct Outputs {
        entity: u64,
        scaled_index: u64,
        stored: u64,
        left: u64,
        right: u64,
        flags: u64,
        selector: u32,
        local_index: u32,
        hint: usize,
        vector0: [u8; 32],
        vector6: [u8; 32],
    }

    core::arch::global_asm!(
        r"
        .text
        .globl larp_rt_collector_run_excerpt
        .seh_proc larp_rt_collector_run_excerpt
larp_rt_collector_run_excerpt:
        push rbp
        .seh_pushreg rbp
        push rdi
        .seh_pushreg rdi
        push r13
        .seh_pushreg r13
        push r14
        .seh_pushreg r14
        push r15
        .seh_pushreg r15
        sub rsp, 0xc0
        .seh_stackalloc 0xc0
        vmovaps [rsp + 0xb0], xmm6
        .seh_savexmm xmm6, 0xb0
        .seh_endprologue
        mov r10, rcx
        mov r11, r8
        mov rdi, [rdx + {records}]
        mov r13d, [rdx + {global}]
        mov ebp, [rdx + {first}]
        mov r15d, [rdx + {total}]
        mov eax, [rdx + {selector}]
        vmovups ymm0, [rdx + {vector}]
        vpxor ymm6, ymm0, ymm0
        vpcmpeqd ymm6, ymm6, ymm6
        vpxor ymm6, ymm6, ymm0
        mov r8, [rdx + {poison}]
        mov [rsp + 0x90], r8
        mov [rsp + 0x98], r8
        mov [rsp + 0xa0], r8
        mov edx, [rdx + {index}]
        mov r8d, 0
        call r10
        pushfq
        pop r10
        mov [r11 + {entity}], rcx
        mov [r11 + {scaled}], r14
        mov rcx, [rsp + 0x98]
        mov [r11 + {stored}], rcx
        mov rcx, [rsp + 0x90]
        mov [r11 + {left}], rcx
        mov rcx, [rsp + 0xa0]
        mov [r11 + {right}], rcx
        mov [r11 + {flags}], r10
        mov [r11 + {selector_out}], eax
        mov [r11 + {index_out}], edx
        mov [r11 + {hint}], r8
        vmovups [r11 + {vector0}], ymm0
        vmovups [r11 + {vector6}], ymm6
        vmovaps xmm6, [rsp + 0xb0]
        vzeroupper
        add rsp, 0xc0
        pop r15
        pop r14
        pop r13
        pop rdi
        pop rbp
        ret
        .seh_endproc
        ",
        records = const std::mem::offset_of!(Inputs, records),
        index = const std::mem::offset_of!(Inputs, index),
        global = const std::mem::offset_of!(Inputs, global),
        first = const std::mem::offset_of!(Inputs, first),
        total = const std::mem::offset_of!(Inputs, total),
        selector = const std::mem::offset_of!(Inputs, selector),
        vector = const std::mem::offset_of!(Inputs, vector),
        poison = const std::mem::offset_of!(Inputs, poison),
        entity = const std::mem::offset_of!(Outputs, entity),
        scaled = const std::mem::offset_of!(Outputs, scaled_index),
        stored = const std::mem::offset_of!(Outputs, stored),
        left = const std::mem::offset_of!(Outputs, left),
        right = const std::mem::offset_of!(Outputs, right),
        flags = const std::mem::offset_of!(Outputs, flags),
        selector_out = const std::mem::offset_of!(Outputs, selector),
        index_out = const std::mem::offset_of!(Outputs, local_index),
        hint = const std::mem::offset_of!(Outputs, hint),
        vector0 = const std::mem::offset_of!(Outputs, vector0),
        vector6 = const std::mem::offset_of!(Outputs, vector6),
    );

    unsafe extern "system" {
        fn larp_rt_collector_run_excerpt(
            entry: *const c_void,
            input: &Inputs,
            output: &mut Outputs,
        );
    }

    struct Excerpt(*mut c_void);

    impl Excerpt {
        fn new(replacement: Option<&[u8]>) -> Self {
            let code: Vec<u8> = INDEX_LOAD
                .into_iter()
                .chain(ORIGINAL)
                .chain([0xc3])
                .collect();
            // SAFETY: private allocation for the short, complete excerpt.
            unsafe {
                let page = VirtualAlloc(
                    std::ptr::null(),
                    4096,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_READWRITE,
                );
                assert!(!page.is_null());
                let excerpt = Self(page);
                std::ptr::copy_nonoverlapping(code.as_ptr(), page.cast(), code.len());
                let mut previous = 0;
                assert_ne!(
                    VirtualProtect(page, 4096, PAGE_EXECUTE_READ, &mut previous),
                    0
                );
                assert_ne!(
                    FlushInstructionCache(GetCurrentProcess(), page, code.len()),
                    0
                );
                if let Some(replacement) = replacement {
                    larp_loader::call_stub(
                        page as usize + INDEX_LOAD.len(),
                        &ORIGINAL,
                        replacement,
                    )
                    .unwrap();
                }
                excerpt
            }
        }

        fn run(&self, input: &Inputs) -> Outputs {
            let mut output = Outputs::default();
            // SAFETY: running the copied excerpt on the AVX2-capable test
            // thread with valid records and a Win64 scratch frame.
            unsafe { larp_rt_collector_run_excerpt(self.0, input, &mut output) };
            output.flags &= 0x8c5; // defined TEST flags: OF, SF, ZF, PF, CF
            output
        }
    }

    impl Drop for Excerpt {
        fn drop(&mut self) {
            // SAFETY: this allocation is exclusive and no call is in flight.
            unsafe { VirtualFree(self.0, 0, MEM_RELEASE) };
        }
    }

    #[test]
    fn rt_collector_prefetch_preserves_win64_record_walk() {
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        let originals = Excerpt::new(None);
        let candidate = Excerpt::new(Some(stub()));
        let mut rng = 0x4c41_5250_5343_454eu64;
        for first in 0..=24 {
            for second in 0..=24 {
                let total = first + second;
                let records: Vec<[u64; 3]> = (0..total)
                    .map(|i| {
                        rng = rng.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(1);
                        let entity = if rng & 15 == 0 { 0 } else { rng };
                        [entity, rng.rotate_left(17), u64::from(i)]
                    })
                    .collect();
                let mut old_order = Vec::new();
                let mut new_order = Vec::new();
                for i in 0..total {
                    let in_first = i < first;
                    let (records_ptr, index) = if in_first {
                        (records.as_ptr(), i)
                    } else {
                        (records[first as usize..].as_ptr(), i - first)
                    };
                    let input = Inputs {
                        records: records_ptr,
                        index,
                        global: i,
                        first,
                        total,
                        selector: u32::from(in_first) << 4,
                        vector: std::array::from_fn(|lane| {
                            (rng.rotate_left(lane as u32) >> 56) as u8
                        }),
                        poison: !records[i as usize][0],
                    };
                    let old = originals.run(&input);
                    let new = candidate.run(&input);
                    assert_eq!(old, new, "first={first}, second={second}, index={i}");
                    assert_eq!(new.entity, records[i as usize][0]);
                    assert_eq!(new.stored, new.entity);
                    assert_eq!((new.left, new.right), (input.poison, input.poison));
                    assert_eq!(new.scaled_index, 3 * u64::from(index));
                    assert_eq!(new.vector0, input.vector);
                    assert_eq!(new.vector6, input.vector.map(|value| !value));
                    assert_eq!(new.flags & 0x40 != 0, new.entity == 0);
                    // The real collector exits on a null record. Keep that
                    // sentinel and order when recording the differential trace.
                    old_order.push((i, old.stored));
                    new_order.push((i, new.stored));
                    if old.entity == 0 {
                        break;
                    }
                }
                assert_eq!(old_order, new_order);
            }
        }
    }

    #[test]
    fn rt_collector_prefetch_executes_only_an_in_bounds_hint() {
        use iced_x86::{Decoder, DecoderOptions, Mnemonic};
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }

        // Make the cache hint observable in a test copy of the assembled
        // stub. LEA uses the same effective address, with a trailing NOP
        // to leave both branch displacements exactly as assembled.
        let mut instrumented = stub().to_vec();
        let hint = Decoder::new(64, &instrumented, DecoderOptions::NONE)
            .iter()
            .find(|i| i.mnemonic() == Mnemonic::Prefetcht0)
            .unwrap();
        assert_eq!(hint.len(), 6);
        let at = hint.ip() as usize;
        instrumented[at..at + 6].copy_from_slice(&[
            0x4e,
            0x8d,
            0x44,
            0xf7,
            (LOOKAHEAD * RECORD_BYTES) as u8,
            0x90,
        ]);
        let observe = Excerpt::new(Some(&instrumented));
        let records = [[1u64, 2, 3]; 24];
        for first_count in 0..=24 {
            for second_count in 0..=24 {
                for first_segment in [false, true] {
                    let len = if first_segment {
                        first_count
                    } else {
                        second_count
                    };
                    for index in 0..24 {
                        let result = observe.run(&Inputs {
                            records: records.as_ptr(),
                            index,
                            global: if first_segment {
                                index
                            } else {
                                first_count + index
                            },
                            first: first_count,
                            total: first_count + second_count,
                            selector: u32::from(first_segment) << 4,
                            vector: [0; 32],
                            poison: !1u64,
                        });
                        let ahead = index as usize + LOOKAHEAD;
                        let expected = records
                            .get(ahead)
                            .filter(|_| ahead < len as usize)
                            .map_or(0, |record| std::ptr::from_ref(record).addr());
                        assert_eq!(
                            result.hint, expected,
                            "first={first_segment}, len={len}, index={index}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "requires the original image via LARP_RT_COLLECTOR_TEST_IMAGE"]
    fn rt_collector_prefetch_checks_the_original_image() {
        let path = std::env::var_os("LARP_RT_COLLECTOR_TEST_IMAGE").expect("original image path");
        let raw = std::fs::read(path).expect("read original image");
        assert_eq!(
            blake3::hash(&raw).to_hex().as_str(),
            super::super::TITLE_IMAGE_BLAKE3
        );
        let info = larp_pe::ImageInfo::parse(&raw).expect("parse original image");
        let mut mapped = vec![0; info.size_of_image as usize];
        for section in &info.sections {
            let start = section.rva as usize;
            let from = section.file_offset as usize;
            let len = (section.file_size as usize).min(section.virtual_size as usize);
            mapped[start..start + len].copy_from_slice(&raw[from..from + len]);
        }
        verify_loop(mapped.as_ptr() as usize, &info).expect("original loop proof");

        // A mismatched site, even with the original section layout, must refuse.
        mapped[SELECT_RVA] ^= 0xff;
        assert!(verify_loop(mapped.as_ptr() as usize, &info).is_err());
    }

    #[test]
    fn rt_collector_prefetch_hint_stays_in_the_selected_segment() {
        use iced_x86::{Decoder, DecoderOptions, Mnemonic, Register};
        let code = stub();
        let instructions: Vec<_> = Decoder::new(64, code, DecoderOptions::NONE)
            .iter()
            .collect();
        let store = instructions.first().unwrap();
        assert_eq!(store.mnemonic(), Mnemonic::Mov);
        assert_eq!(store.memory_base(), Register::RSP);
        assert_eq!(store.memory_displacement64(), 0xa8);
        assert_eq!(store.op1_register(), Register::RCX);
        assert_eq!(instructions.last().unwrap().mnemonic(), Mnemonic::Ret);
        assert_eq!(instructions.last().unwrap().next_ip() as usize, code.len());

        let hint = instructions
            .iter()
            .find(|i| i.mnemonic() == Mnemonic::Prefetcht0)
            .unwrap();
        assert_eq!(hint.memory_base(), Register::RDI);
        assert_eq!(hint.memory_index(), Register::R14);
        assert_eq!(hint.memory_index_scale(), 8);
        assert_eq!(
            hint.memory_displacement64(),
            (LOOKAHEAD * RECORD_BYTES) as u64
        );
        let restore = instructions
            .iter()
            .find(|i| {
                i.ip() >= hint.next_ip()
                    && i.mnemonic() == Mnemonic::Mov
                    && i.memory_base() == Register::RSP
                    && i.memory_displacement64() == 0xa8
            })
            .unwrap();
        let chase_prefetches = instructions
            .iter()
            .filter(|i| i.ip() >= hint.next_ip() && i.ip() < restore.ip() && i.mnemonic() == Mnemonic::Prefetcht0)
            .count();
        assert_eq!(chase_prefetches, 3);
        let guards: Vec<_> = instructions
            .iter()
            .filter(|i| i.mnemonic() == Mnemonic::Jbe)
            .collect();
        assert_eq!(guards.len(), 2);
        assert!(
            guards
                .iter()
                .all(|i| i.near_branch_target() == restore.ip())
        );
    }

    #[test]
    fn rt_collector_v2_preserves_walk_and_decodes_patches() {
        use iced_x86::{Decoder, DecoderOptions, Mnemonic, Register};

        // Patch A: decode at 0x1402926b0 and confirm mov eax, [0x1477ae494]; prefetcht0 [r15+0x1d0]; nop.
        let insns: Vec<_> = Decoder::with_ip(64, &PATCH_A_BYTES, 0x1402_926b0, DecoderOptions::NONE)
            .iter()
            .collect();
        assert_eq!(insns.len(), 3, "{insns:?}");
        assert_eq!(insns[0].mnemonic(), Mnemonic::Mov);
        assert_eq!(insns[0].op0_register(), Register::EAX);
        assert_eq!(insns[0].memory_displacement64(), 0x1477_ae494);
        assert_eq!(insns[1].mnemonic(), Mnemonic::Prefetcht0);
        assert_eq!(insns[1].memory_base(), Register::R15);
        assert_eq!(insns[1].memory_displacement64(), 0x1d0);
        assert_eq!(insns[2].mnemonic(), Mnemonic::Nop);

        // Verify Patch B1 stub decodes to the 3 replayed moves + 6 cache-line prefetches + ret.
        let b1_dec: Vec<_> = Decoder::new(64, stub_rbp_warm(), DecoderOptions::NONE)
            .iter()
            .collect();
        assert_eq!(b1_dec.len(), 10, "{b1_dec:?}");
        assert_eq!((b1_dec[0].mnemonic(), b1_dec[0].op0_register(), b1_dec[0].memory_base()), (Mnemonic::Mov, Register::RBP, Register::RAX));
        assert_eq!((b1_dec[1].mnemonic(), b1_dec[1].op0_register(), b1_dec[1].memory_base()), (Mnemonic::Mov, Register::RAX, Register::RDX));
        assert_eq!((b1_dec[2].mnemonic(), b1_dec[2].op0_register(), b1_dec[2].op1_register()), (Mnemonic::Mov, Register::RCX, Register::RDX));
        for (idx, disp) in [0u64, 0x40, 0x80, 0xc0, 0x100, 0x140].into_iter().enumerate() {
            assert_eq!(b1_dec[3 + idx].mnemonic(), Mnemonic::Prefetcht0, "b1[{idx}]");
            assert_eq!(b1_dec[3 + idx].memory_base(), Register::RBP, "b1[{idx}]");
            assert_eq!(b1_dec[3 + idx].memory_displacement64(), disp, "b1[{idx}]");
        }
        assert_eq!(b1_dec[9].mnemonic(), Mnemonic::Ret);

        // Verify helper stubs end with ret and carry expected prefetch instructions.
        for (name, bytes, want) in [
            ("b1", stub_rbp_warm(), Mnemonic::Prefetcht0),
            ("b2", stub_rbp_loop(), Mnemonic::Prefetcht0),
            ("d", stub_emit_prefetchw(), Mnemonic::Prefetchw),
        ] {
            let dec: Vec<_> = Decoder::new(64, bytes, DecoderOptions::NONE).iter().collect();
            assert_eq!(dec.last().unwrap().mnemonic(), Mnemonic::Ret, "{name}");
            assert!(dec.iter().any(|i| i.mnemonic() == want), "{name} missing {want:?}");
        }

        // Differential test for stub_v2 using real heap-backed dummy entities.
        if !std::is_x86_feature_detected!("avx2") {
            return;
        }
        let originals = Excerpt::new(None);
        let candidate = Excerpt::new(Some(stub_v2()));
        let leaf = Box::new([0u64; 16]);
        let mut sub_valid = Box::new([0u64; 16]);
        sub_valid[10] = leaf.as_ptr() as u64; // +0x50 -> valid readable leaf
        let mut sub_small = Box::new([0u64; 16]);
        sub_small[10] = 0x100; // +0x50 -> small-int guard path
        let sub_null = Box::new([0u64; 16]); // +0x50 -> null guard path
        let mut ents: Vec<[u64; 96]> = vec![[0u64; 96]; 24];
        for (idx, e) in ents.iter_mut().enumerate() {
            e[1] = match idx % 4 {
                0 | 2 => sub_valid.as_ptr() as u64,
                1 => sub_small.as_ptr() as u64,
                _ => sub_null.as_ptr() as u64,
            }; // +0x08 -> valid/small/null +0x50 chase chains
        }
        for first in 0..=12 {
            for second in 0..=12 {
                let total = first + second;
                let records: Vec<[u64; 3]> = (0..total)
                    .map(|i| {
                        let ptr = if i % 7 == 5 { 0 } else { ents[i as usize].as_ptr() as u64 };
                        [ptr, 0x1234, u64::from(i)]
                    })
                    .collect();
                for i in 0..total {
                    let in_first = i < first;
                    let (records_ptr, index) = if in_first {
                        (records.as_ptr(), i)
                    } else {
                        (records[first as usize..].as_ptr(), i - first)
                    };
                    let input = Inputs {
                        records: records_ptr,
                        index,
                        global: i,
                        first,
                        total,
                        selector: u32::from(in_first) << 4,
                        vector: [0x5a; 32],
                        poison: !records[i as usize][0],
                    };
                    let old = originals.run(&input);
                    let new = candidate.run(&input);
                    assert_eq!(old, new, "v2 first={first}, second={second}, index={i}");
                }
            }
        }
    }
}
