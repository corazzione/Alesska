# Engineering lessons

Append only. Use stable IDs and redacted evidence references. Dates record when the lesson was logged. Separate measured observations from suspected causes. Supersede an entry by appending a link from its ID to the new ID. Keep active invariants beside their code and [regression tests](../development/regressions.md).

## ENG-0001 | 2026-12-16 | 1080q W1/W4

Eager close, fast-drive, 1080p Quality, 8 GB RTX. Measured raw intervals >=50 ms went from 18 -> 193. Control 8cf7daa6 stopped at 75.02 s. Default 074cd431 was contaminated at 172.05 s. This comparison is INVALID. The counts warn against relying on prep means and cannot estimate an effect.

Cause: suspected driver contention or scheduling. Require matched complete clean runs, tail times and hitches per minute before revisiting. superseded-by: null

## ENG-0002 | 2026-12-16 | af43e43 shader_cache.rs

8 GB cache eligibility, RTX 3070 reporting 8017 MiB. Measured source behavior requires release host readiness, effective view limits, vendor eligibility and matching source, settings and signature. Do not gate out this adapter using an 8192 MiB cutoff. A table alone cannot prove cache neutrality.

Cause: suspected profile mismatch until the adapter, effective settings, signature and fallback reason are logged. Recheck a real embedded output-key hit and intentional source fallback in Full and Play, then warm reuse. superseded-by: null

## ENG-0003 | 2026-12-16 | Clancy v1.9.1 b8751fc0

Warm scored 1080q. Measured leg 3 device loss with exit 2289696773 after three_quarters, no finish, 139.06/172 s and 3338 intervals. The 75% checkpoint was the last marker. A summary still existed.

Cause: suspected device failure mechanism remains unresolved. Suppress the leg delta, mark the whole comparison INVALID and keep earlier legs diagnostic-only. Require a complete rerun. superseded-by: null

## ENG-0004 | 2026-12-16 | v0.7.7 opt-in A/B screen

RTX 3070, 6C/12T, fast-drive at 180 km/h. Measured p99 changes in the streaming screen were LARP_CBV_SCRATCH_REUSE=1 +14.7%, LARP_ASYNC_CLOSE=1 +27.9% with -3.7% FPS and LARP_COPY_SLAB_BINS=1 +19.0% despite -428 MB peak VRAM.

Cause: suspected streaming contention. Light-scene or VRAM wins did not offset worse streaming tails. Keep all three switches opt-in (default OFF). Retest independently after scheduling changes with repeated matched routes and separate visual and motion checks. superseded-by: null

## ENG-0005 | 2026-12-25 | Release compiler target-cpu A/B (Ryzen 9 5900X + RX 6800 XT)

Matched 1080p `series-s` route (RT ON, FSR Quality `0.6667`, FG OFF, `thin` LTO, `CGU=16`). Switching `-C target-cpu=x86-64-v3` to `-C target-cpu=znver3` regressed average FPS by `-2.33` to `-2.75 FPS`.

Cause: suspected instruction scheduling / icache expansion hurting hot dispatch loops on Zen 3. Keep `-C target-cpu=x86-64-v3` as the standard release/benchmark target. superseded-by: null

## ENG-0006 | 2026-12-25 | Dual-CCD affinity split A/B (Ryzen 9 5900X)

Matched 1080p `series-s` route. Disabling the dual-CCD L3/audio split via `LARP_CORES=free` or `primary` regressed FPS by `-5.30` to `-5.39 FPS`. Moving background threads with `BACKGROUND_MASK=ccd1` regressed `-1.70 FPS`.

Cause: cross-CCD L3 misses and contention with audio/background workers. Keep dual-CCD L3/audio split default ON and do not pin background threads onto CCD1. superseded-by: null

## ENG-0007 | 2026-12-26 | Wave 19A LARP_THIN_SPLIT_CHUNKS (reverted)

Matched 1080p `series-s` route, candidate commit `f05da5b7d` (reverted to `ce216f0bb`). Across `LARP_THIN_SPLIT_CHUNKS=16/24/40` (>50k splits, 0 errors), average FPS dropped to `25.45–26.25 FPS` with `+14–17 ms` total CPU (`run_phases=24.42 ms`, `total_cpu=113.8–116.8 ms`). `split=40` trimmed `thin_wait` p95 by `-2.0 ms`, but lost overall.

Cause: split/merge bookkeeping overhead outweighed minor `thin_wait` tail gains. Do not retry thin-chunk splitting without first cutting per-chunk overhead or changing the bottleneck inside `run_phases`. superseded-by: null

## ENG-0008 | 2026-12-26 | Wave 19B / 20A queue_put WaitOnAddress yield hook

Matched 1080p `series-s` route (`e324e9248`). Ported `apps/larp/src/queue_put.rs` (`LARP_QUEUE_PUT_YIELD`, default ON) and added an inline `lock cmpxchg` + `SLEEPING == 0` fast path with lazy `Instant::now()`. Measured `26.29 FPS` (`p95=47.76 ms`, `p99=57.80 ms`, 20 hitches) with `LARP_QUEUE_PUT_YIELD=0` vs `27.16 FPS` (`+0.87 FPS`, `p95 -4.02 ms`, `p99 -5.88 ms`, -5 hitches, `1024+` waits max `1.71 ms`) with fast path ON; a subsequent clean zero-env run recorded `27.46 FPS` (`p95=44.41 ms`, `p99=51.92 ms`, 17 hitches, `ERR=0`).

Cause: avoiding eager FFI/clock calls on the uncontended path cut overhead (~`+0.43 FPS` over the initial port) while preserving bounded wait backoff. Keep `LARP_QUEUE_PUT_YIELD` default ON with `=0` kill switch. superseded-by: null

## ENG-0009 | 2026-12-26 | ENG-0004 status update in Alesska (dual-CCD RDNA 2)

Supersedes ENG-0004 partially for Alesska builds on dual-CCD RDNA 2: `LARP_CBV_SCRATCH_REUSE` (`crates/larp-gpu/src/draw.rs`) and `LARP_COPY_SLAB_BINS` (`crates/larp-gpu/src/ownedslab.rs`) are now **default ON** with `=0` kill switches after Wave 2 A/B verification. `LARP_ASYNC_CLOSE` remains **default OFF**.

Cause: scheduling and submission paths evolved substantially since `v0.7.7`. Re-evaluate independently on 6C/12T NVIDIA hardware before claiming universal wins there. superseded-by: null

## ENG-0010 | 2026-12-26 | v1.0.0 RX 6750 XT deadlock & updater host mismatch

External report on `v1.0.0` (RX 6750 XT, 12 GB): `alesska.exe` hung at frame 278 in `PipelineWait` and exited `0xcfffffff`, while the launcher updater returned HTTP 404 against `git.gtahub.pk`.

Cause: the `PipelineWait` hang was addressed in `v1.0.1` (`1108029f9`; guarded by `claim_direct_transitions_and_balances_waiting` and `driver_cache_default_is_nvidia_only`), and the updater host in `launcher/src-tauri/src/updater.rs` / `updater/history.rs` was moved to Forgejo's canonical host `git.gtahub.st`. Older `v1.0.0` installs cannot self-update through the broken host and must install `v1.0.1+` manually; adding a GitHub mirror fallback remains open. superseded-by: null


## ENG-0011 | 2026-12-26 | Reuse of subrender wave scratch

An A/B on the 1080p series-s route tested thread-local reuse of the scheduler's task, phase and output arrays. Three controls measured 26.49, 27.99 and 25.80 FPS. Three candidates measured 27.92, 27.67 and 26.54 FPS. The separate capture invocation also scored 25.43 FPS, p95 47.08 ms and 21 hitches. The candidate was reverted after the regression. The runs showed substantial variation and do not establish a sustained gain.

Keep the existing allocation strategy until a scoped measurement shows that clearing the arrays materially affects the frame. Repeat matched controls and inspect tails and hitches before promotion. superseded-by: null
