# Changelog

## 1.0.2 — 2027-01-01

Major GPU/CPU micro-optimization, shader codegen, memory, and launcher diagnostics update over v1.0.1 (zero visual regressions, verified with daytime and nighttime captures).

### Highlights
- **Waves 30–32 — GPU, audio, mip & shader optimizations:**
  - `copy_queue_parallel=false` default on native AMD/NVIDIA, `LARP_PRELUDE_UPLOADS=all` default on (eliminates steady `gpu_wait`), `LARP_RT_SCOPED_BARRIERS=true` default on, and 8×8 array GPU detile dispatch.
  - 8-slot title audio command ring (`LARP_AUDIO_RING_8`), `LARP_TEXTURE_AT_CACHE` default on, demand-zero `VirtualAlloc` mip pool (`LARP_MIPS_DEMAND_ZERO`), and opt-in `LARP_JOB_WORKER_CAP` (off by default).
  - Shader translator & RDNA 2 fixes: `fold_const_nonzero_legacy_muls` under `fast_fp`, dropped redundant TGSM fence bit when no shared globals are touched, RDNA 2 non-uniform indirect lighting fix (`0x3e7c51f5a390d0f0`), `CS_Slod_Batch*` wave32 fenced LDS meetings, `LARP_RT_LOADING_ZEROS` on AMD updatable BLAS, and built-in native `float16_t` replacement for `f8425d3c03df62a0`.
  - Refreshed verified 5-profile embedded shader translation manifest (`nvidia`, `amd`, `amd-rdna2`, `amd-rdna4`, `amd-wine`) so upgrading players only recompile shaders whose output changed.
- **Descriptor table & buffer fast paths (Waves 18D–18E):** skipped `TextureSide` lookup on buffer views in `readable()`, added per-`State` lock-free `held_copies` deduplication, expanded `HELD_LATELY_SETS` / `USED_LATELY_SETS` to 256, retained 2 recent `FrameSet`s in `Mine`, checked `SHARED` before locking `MINE` in `take_placed()`, and deduplicated `note_open_use` per list.
- **Lock contention & title queue sync (Waves 19B–20A):** ported `queue_put` `WaitOnAddress` yield hook (`LARP_QUEUE_PUT_YIELD`, default on) with inline `lock cmpxchg` fast path and lazy `Instant` timing (adapted from `ka1qux/clancy-larp`, GPL-3.0).
- **Memory & DLSS-NR fixes:** lowered default DStorage decoded-data cache from 192 MiB to 0 on 15–23 GiB RAM systems (`LARP_INFLATE_CACHE_MB` override preserved), and fixed DLSS-NR local model validation for Windows 8.3 short paths (e.g., short `TEMP` profile names).
- **Launcher & diagnostics:** added copyable hardware profile (CPU model, GPU, VRAM, RAM, driver, OS) to the System page and diagnostic reports (all 14 locales), upgraded opt-in `LARP_PC_PROF` multi-thread RIP sampler and lock-free `PHASE_TAIL_PROF` makespan profiler (zero overhead when off), and added an opt-in PresentMon diagnostic runner (`scripts/profile-presentmon.ps1`).

### Performance Summary (Measured)
*Measured on Ryzen 9 5900X + RX 6800 XT (`vice-city-downtown-1`, `1920×1080`, `series-s`, RT ON, FSR Quality, FG OFF):*
- **Warm Thin-LTO (`x86-64-v3`):** `26.94 FPS` (`p95 46.56 ms`) → **`28.09–28.57 FPS` (mean `28.33 FPS`, `+1.39 FPS`)**, `p95 40.89–41.81 ms` (`-5.21 ms`), `p99 43.64–45.14 ms`, `gpu_wait = 0.00 ms`, `pso_wait = 0.00 ms`, `ERR = 0`.
- **Shipping Fat-LTO (`CGU=1`, `x86-64-v3`):** **`27.40–27.72 FPS`**, `p50 35.41 ms`, `p95 44.30 ms`, `p99 48.64 ms`, **`hitches = 7–9`** (down from 10–14 in v1.0.1), `gpu_wait = 0.00 ms`, `pso_wait = 0.00 ms`, `ERR = 0`.

## 1.0.1 — 2026-12-25

Major CPU, scheduler, memory-path, and descriptor-table optimization update over v1.0.0 (zero visual changes, verified with day/night captures).

### Highlights
- **Dual-CCD topology & audio offload:** symmetric CCD split enabled by default on dual-CCD Ryzen CPUs (isolating title workers and `larp-list-*` threads per CCD to eliminate cross-CCD L3 thrashing), `TIME_CRITICAL` audio threads offloaded to the secondary CCD (`LARP_AUDIO_CORES=layer`), auto 8 subrender workers, and auto 2 MiB `MEM_LARGE_PAGES`.
- **Subrender scheduler & phase splits:** Dynamic LPT scheduling with ready-phase hoisting enabled by default (`LARP_SUBRENDER_LPT=all`, `LARP_LPT_HOIST_DEP=ready`), `LARP_SUBRENDER_SKIP_YIELD=1` default on, and `LARP_P78_SPLIT=1` default on for dual-CCD CPUs (with `LARP_P11_SPLIT_6B` kept opt-in).
- **Surgical title optimizations:** fast entity scan at `0x227a320` (prefetch + modular-inverse division), RT gather optimizations inside `0x3261fd0` (inlined `0x4ee1290`, fixed Patch B1 at `0x32644fb`, 3-stage chase prefetch cutting gather time by ~0.8–1.1 ms/frame), and `LARP_RECOMP_ALLOC` enabled by default (`0x4d9f6c0` audio buffer zeroing).
- **Thin translator, sendprep & GPU memory:** tuned CCD1-split thin translator (`10t`, `above_normal`, `200 µs` spin) and `sendprep` (`parts=3`, `min_weight=64`, `max_inflight=6`), `LARP_CARRIERS=1` default on, ReBAR direct writes with `WaitOnAddress` cut sync, 4-way parallel large direct `heapfeed` WC writes, copy-queue geometry tiles, deferred FSR dispatches on thin lists, RT shadow span cache, and async allocator reset pool (opt-in).
- **Descriptor tables & caching:** enabled `own_table_cache` for multi-table stages via `Source::CachedOwn` (-70% `own_built`, -65% `tl_words_put`), defaulted `LARP_TRANSIENT_TABLE_CACHE` off (-1.22 Gcyc/5s), added single-snapshot read-only `stage::probe_or_find` with memo insertion in `State::read_entry`, and switched post-`made_ready` checks to `Seen::ready_synced`.
- **AMD & launcher fixes:** canonical `git.gtahub.st` release/updater host and live VIrage v0.7.3 URL, direct claim of `NOT_QUEUED` pipelines in `wait_for`, and skipped default NVIDIA driver-cache scan on AMD GPUs.
- **Opt-in diagnostics:** added zero-overhead opt-in profilers (`LARP_THREAD_PROF`, `LARP_PC_PROF`, `LARP_FRAME_PROF`, `LARP_P78_RIP_PROF`, `LARP_THIN_OP_PROF`, `LARP_BIND_PROF`, `LARP_BL_PROF` with TLS batching).
- **Credits:** incorporates/adapts techniques from `vodka-rdna` (PR #4/#5/#6/#7/#8/#10), `larp-more-better`, `freaky-larp`, and `recompdev/tequila`.
- **Official mirrors:** primary Forgejo repository at `https://git.gtahub.pk/Corazzione/Alesska` and public GitHub mirror at `https://github.com/corazzione/Alesska` (for PortWatch Lab submissions and releases).

### Performance Summary (Measured & Estimated)
*Measured on Ryzen 9 5900X + RX 6800 XT (`vice-city-downtown-1`, RT ON, FSR Quality, FG OFF):*
- **1080p `series-s`** (`1280×720 → 1920×1080`): **`17.78 → 26.6–28.7 FPS` (+49% to +61%)**, p99 down to ~43–46 ms, hitches down from 20+ to 10–14 (`CPU is the limit`, GPU 78–84%, VRAM 6.5–6.7 GB).
- **PortWatch Lab standard — 4K `series-x`** (`2560×1440 → 3840×2160`): **`24.07 FPS`**, p50 `40.75 ms`, p95 `52.33 ms`, p99 `59.76 ms` (`GPU is the limit`, GPU 92–96%, VRAM 10.1 GB).

| Setup | Estimated Gain vs v1.0.0 | Main Drivers |
|---|---|---|
| **Dual-CCD Ryzen (5900X/5950X/7900X/7950X/9900X/9950X)** | **+40% to +60% (measured on 5900X)** | Dual-CCD L3 split, audio offload, `P78_SPLIT`, `LPT=all`, `SKIP_YIELD`, RT gather & descriptor table wins |
| **Single-CCD Ryzen / Intel monolithic (5800X3D/7800X3D/9800X3D, i5/i7/i9)** | **+15% to +30% (est.)** | `LPT=all`, `SKIP_YIELD`, `LARP_CARRIERS`, RT gather & `0x227a320` opts, `Source::CachedOwn`, `probe_or_find`, deferred FSR |
| **AMD RDNA 2 / 3 / 4 (RX 6000–9000)** | **+20% to +55% incl. CPU (est.)** | Skipped NVIDIA cache scan, ReBAR direct WC writes, copy-queue tiles, deferred FSR dispatches, CPU wins above |
| **NVIDIA RTX (30/40/50 series)** | **+15% to +45% incl. CPU (est.)** | ReBAR direct writes, `LARP_CARRIERS`, RT shadow span cache, subrender LPT/splits, descriptor table wins |

## 1.0.0 — 2026-12-24

First public Alesska release, built on the unified v0.9.2 base with integrated `vodka-rdna` and `larp-more-better` improvements.

### Highlights
- **Alesska identity & launcher v1.0.0:** new geometric A emblem, dark violet (`#8B5CF6`) / lilac (`#A78BFA`) / launch cyan (`#67E8F9`) theme preset (`alesska`), animated SVG splash respecting `prefers-reduced-motion`, and Windows `.ico` / PNG assets.
- **Full user-visible rebrand:** removed all visible legacy brand strings and Fluxer links across the launcher (14 locales), in-game F9 performance overlay, F10 settings menu, window title, stats bar, and runtime logs, while preserving internal compatibility markers and saved configs.
- **Guided Windows installer & portable ZIP:** ships `Alesska-Setup.exe` (no admin required, optional Desktop and Start Menu shortcut checkboxes, launch on finish) alongside portable `alesska-win64.zip` (`alesska.exe` + `Alesska-Launcher.exe`).
- **Official links & updater:** repository, releases, issues, and update checks pointed to `https://git.gtahub.pk/Corazzione/Alesska`; Ko-fi updated to `https://ko-fi.com/corazoniv`.
- **Downloadable runtimes out-of-the-box:** expanded game/core auto-detection (including `target/release` and `game/`), added safe fallback runtime root when no core executable is selected yet, added **Install all optional** (excluding experimental 745 MB `dlss-nr*` archives from bulk install), and verified all upstream runtime endpoints return HTTP 200 with SHA-256 checks intact.
- **Repository cleanup & docs:** added bilingual `README.md` / `docs/README.pt-BR.md` with visual identity assets (`docs/brand/`), `CREDITS.md` honoring original creators, tightened `.gitignore` for local configs/SDKs/logs/PGO profiles, and removed internal scratch notes.
- **Integrated performance & stability base:** includes `vodka-rdna` PR #7 (D3D12MA pool-lock sharding, texture fast-placement, view mirror default on) and `larp-more-better` PR #126 (Reflex `bUseMinQueueTime` with fallback) & PR #148 (ray reconstruction bright-ray clamping).
