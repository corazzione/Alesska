# Measuring a performance change

Start with the actual regression and a decision criterion. Examples include a frame-time tail, time to interactive startup, or memory retained after a repeated workload. Choose the metric and capture window before looking at results.

## Current Alesska build and benchmark parameters

Keep benchmark runs matched on compiler flags, runtime defaults and scene settings. Note that the workspace [Cargo.toml](../../Cargo.toml) release profile defaults to `lto = "fat"` and `codegen-units = 1`; iterative A/B benchmark builds may override to `thin` LTO and `codegen-units = 16` for faster link times **provided both control and candidate use the same flags**.

| Parameter | Current standard | Notes |
| --- | --- | --- |
| Target ISA | `-C target-cpu=x86-64-v3` | **Never use `-C target-cpu=znver3`** — measured `-2.33` to `-2.75 FPS` regression on Zen 3 + RX 6800 XT (see [ENG-0005](../engineering/lessons.md)). |
| Release LTO / CGU | Repo default: `fat` / `1`; fast A/B override: `thin` / `16` | Never compare a `fat` control directly against a `thin` candidate. |
| Default-ON runtime paths | Dual-CCD L3/audio split, 8 subrender workers, `LARP_P78_SPLIT`, `LARP_SUBRENDER_SKIP_YIELD`, `LARP_QUEUE_PUT_YIELD`, `LARP_CARRIERS`, `LARP_HEAP_DIRECT`, `LARP_OBJECT_DIRECT`, `LARP_CBV_SCRATCH_REUSE`, `LARP_COPY_SLAB_BINS`, `Source::CachedOwn`, `TransientMode::Off`, `LARP_SKIP_TITLE_CLWB`, `MEM_LARGE_PAGES` auto | Verify exact behavior in source before flipping a switch; keep kill switches (`=0`) working. |
| Reference local baseline (1080p `series-s`, RT ON, FSR Quality `0.6667`, FG OFF, uncapped, Ryzen 9 5900X + RX 6800 XT) | `27.46 FPS` (`p50=35.56 ms`, `p95=44.41 ms`, `p99=51.92 ms`, `hitches=17`, `ERR=0`, `pso_wait=0.00`) | Reference point for the `e324e9248` build (`queue_put` fast path ON, zero extra env). Re-baseline whenever switching hardware, preset or route. |

### Measured CPU-side bottlenecks (reference profile)

From `PHASE_TAIL_PROF` (`LARP_LIGHTING_PROF=1`) + `FRAME_PROF` (`LARP_THREAD_PROF=1`) on the reference 1080p `series-s` route:

- `run_phases = 23.10 ms` / `between = 13.69 ms` (`total = 36.79 ms`): top-10 blockers (`P78B` 39.0%, `p13(+0x11544b0)` 15.7%, `p15(+0x4adb60)` 10.5%, `P11B` 6.7%, `p21(+0x657280)` 6.4%, `LightC` 5.0%, `p69(+0xdc0120)` 4.5%, `p24` 3.4%, `LightB` 3.2%, `P11A` 2.9%) all finish around `17.6–19.1 ms`, leaving a **`4.0–5.5 ms` `tail_gap`** inside `run_phases`.
- `FRAME_PROF` breakdown: `thin_wait = 8.73 ms`, `prep = 5.59 ms` (`setup=0.90`, `ref=1.47`, `send=3.24`: `obj=1.61`, `cq=0.67`, `tex=0.44`, `mips=0.24`, `async=0.88`), `present = 1.50 ms`, `pre_prep = 1.07 ms`, `gpu_wait = 0.00 ms`.
- `BL_PROF` shows `bl_fbuf_rep_oth` remains the largest descriptor/buffer bucket (~26.2%).

## Opt-in profiler flags

Keep all profilers **OFF** during scored A/B runs (profiling itself adds `~0.5–1.2 FPS` of overhead). Enable only in dedicated diagnostic runs:

| Env flag | Where | Output / purpose |
| --- | --- | --- |
| `LARP_LIGHTING_PROF=1` | `apps/larp/src/subrender.rs` | Emits `RUN_PHASES_PROF`, `PHASE_TOP_PROF`, `PHASE_TAIL_PROF` (makespan blockers), `P78_SPLIT_PROF`, `P11_SPLIT_PROF`, `LIGHTING_SPLIT_PROF`. |
| `LARP_P78_RIP_PROF=1` | `apps/larp/src/subrender.rs` | Samples RIP hotspots inside phase 78 (`0x3261fd0`). |
| `LARP_THREAD_PROF=1` | `crates/larp-gpu/src/host.rs`, `heapfeed.rs` | Emits `FRAME_PROF` per-stage frame breakdown (`thin_wait`, `prep`, `present`, `gpu_wait`). |
| `LARP_BIND_PROF=1` | `crates/larp-gpu/src/draw.rs` | Sub-stage cycle profiler for `bind()`, `execute_indirect()`, `dispatch()`. |
| `LARP_BL_PROF=1` | `crates/larp-gpu/src/draw.rs` | Buffer/descriptor bucket breakdown inside `draw.rs`. |
| `LARP_THIN_OP_PROF=1` | `crates/larp-gpu/src/list/thin.rs` | Per-opcode cycle & count profiler for thin-list translation. |
| `LARP_THIN_TRACE_MS=<N>` | `crates/larp-gpu/src/list/thin.rs` | Traces thin-list chunks exceeding `N` ms (e.g. `LARP_THIN_TRACE_MS=5`). |
| `LARP_PC_PROF=1` | `crates/larp-gpu/src/overlay/perf.rs` | Overlay/present-side CPU profiler. |

## Rejected / do-not-retry candidates

Do not re-spend benchmark slots on these unless the underlying scheduler, CPU topology or compiler changed materially:

| Candidate | Measured result | Reason rejected |
| --- | --- | --- |
| `-C target-cpu=znver3` | `-2.33` to `-2.75 FPS` | Worse codegen/icache vs `x86-64-v3` on Zen 3 + RX 6800 XT ([ENG-0005](../engineering/lessons.md)). |
| `LARP_CORES=free` / `primary` | `-5.30` to `-5.39 FPS` | Loses dual-CCD L3/audio isolation ([ENG-0006](../engineering/lessons.md)). |
| `BACKGROUND_MASK=ccd1` | `-1.70 FPS` | Starves worker/background overlap on CCD1 ([ENG-0006](../engineering/lessons.md)). |
| `LARP_THIN_SPLIT_CHUNKS=16/24/40` | `25.45–26.25 FPS` (`+14–17 ms` CPU) | Small `thin_wait` p95 win erased by split/merge CPU overhead ([ENG-0007](../engineering/lessons.md)). |
| `LARP_RECOMP=1` + `tupdate` | `-0.72 FPS` | Slower than native/hooked path on current hot set. |
| `LARP_QUEUE_PUT_YIELD=0` | `-0.87 FPS`, `p95 +4.02 ms`, `p99 +5.88 ms` | Inline `lock cmpxchg` + `SLEEPING == 0` fast path beats disabled hook ([ENG-0008](../engineering/lessons.md)). |
| `LARP_ASYNC_CLOSE=1` | `+27.9%` p99, `-3.7%` FPS (RTX 3070) | Streaming contention; keep default OFF ([ENG-0004](../engineering/lessons.md)). |
| `LARP_P11_SPLIT_6B=1`, `LARP_OBJECT_SEND_PARALLEL=1`, `LARP_SUBRENDER_WAVE_BOOST=1`, `LARP_SUBRENDER_A2_FIRST=1`, `LARP_PRELUDE_UPLOADS=1`/`all`, `LARP_INDIRECT_ADAPTIVE_SPLIT=1`+`CLAMP_HOIST=1`, `LARP_PROMOTED_CONTENT_REPLAY=1` | Regressed or neutral in matched A/B | Keep disabled/reverted unless a prerequisite bottleneck is removed first. |
| `LARP_CARRIERS=0`, `LARP_HEAP_DIRECT=0` | Regressed | Active default-ON paths; keep only as diagnostic kill switches. |

## A repeatable comparison

1. Record build IDs and source state, CPU, GPU and driver, RAM, OS, power mode, display, profile, resolution, graphics preset, RT, upscaling, frame generation, cap, VSync, cache state and monitoring method. Compare matching configurations. Use isolated test data.
2. Choose one scene, save fixture, camera path, input script and duration. Verify seat, camera unlock, menu state and input context. Separate loading and first-run compilation from steady play. Keep the same sampler. No concurrent builds or other captures.
3. Warm both builds equally for warm runs. Alternate order across repeats. Aim for at least three valid runs per build and retain each run. For a rare hitch compare total observation time too. Keep raw captures out of Git.
4. Report individual runs and medians with spread. Record the sample count and frame-time p50, p95, p99, maximum and gaps over the chosen thresholds per minute. If reporting 1% low FPS, state the formula. One convention is 1000 divided by the mean of the slowest 1% of frame intervals in milliseconds, rounding the interval count up.
5. Distinguish base, presented and displayed frames. Keep dropped frames and excluded windows visible. A parenthesized overlay estimate does not establish physical scanout. Compare like measurements.

Include [automatic frame pacing](../visual-regression.md#automatic-frame-pacing)
for every VIrage pass. Report both sides' median and p95 absolute changes between
consecutive frame times and the count, total pairs and percentage over 10 ms.
Include the separate 10 to 30 second window for `city-cpu-night`. Investigate
review flags alongside FPS and hitch rates. Calibrate hard limits only after
repeated matched controls.

## Interpret carefully

Line up timestamps across captures, including time zones and process age. A long interval in GPU wait can reflect missing submissions. CPU busy in a presentation trace can include elapsed time while descheduled. Host counters may overlap. Avoid adding them or diagnosing a cause from coincidence.

When parsing logs such as `victory.log` with regexes, strip ANSI escape sequences (`\x1b\[[0-9;]*m`) first so color codes do not split metrics or match tokens.

For a suspected stall preserve the exact interval and the adjacent frames. Check queue activity, runnable versus blocked time and the relevant call stacks. Record competing explanations and the cheapest test to distinguish them. Report regressions even when average FPS improved. A microbenchmark supports a claim about that workload only.

## Video memory after a graphics change

Restart between comparisons and vary one environment variable at a time. Use a fixed camera and a warm scene. Record local and shared memory, pool sizes, GPU waits and the pressure level. A return to level zero can still leave no room under the copy placement limit. The log reports the mover's sampled card use, limit and remaining room in MiB.

| Runtime control | Default | Comparison |
|---|---|---|
| `LARP_RESET_TARGET_VIEWS` | On | Set to `0` to disable standalone target cleanup and the late heap recheck. Change render scale and back eight times. Check cleared and deferred slots, `drain_ms`, `walk_ms` and whether Textures and AliasPool return to their original range within 30 seconds. After eight drains without a clear, retries should stop until a new reset batch arrives. |
| `LARP_RESIDENCY_ALIAS_POOL` | On except for committed targets on NVIDIA under Wine/Proton | Active shared heaps request high priority and retired heaps request normal, including on NVIDIA under Wine/Proton. With a known budget and sharing off, committed writable textures (including depth and stencil twins) request high priority except on NVIDIA under Wine/Proton, where the driver chooses. Set `0` or `off` to leave both paths to the driver, or `1` to enable both. Sharing follows the first usable budget (off at 10 GiB or more) unless overridden by `LARP_ALIAS_SHARE`. Compare 25 minutes of streaming, menu return and GPU wait at matching draw counts. |

## Visual regression checks

Keep all screenshot, video and replay capture switches off during scored runs. Separately capture a versioned baseline, an unchanged repeat and the candidate. Match the fixture, camera, input, hardware, settings, pipeline readiness and cache warmth. Save original frames and metadata privately outside Git. Use the prologue for repeatable shots and add driving, city or water runs for effects it does not show.

Match several recognizable moments by scene content. Inspect the full frames and local differences for geometry, texture detail, lighting, shadows, reflections and HUD. Compare full-frame metrics and local heatmaps against the unchanged repeat and check that known damage raises a flag. Use aligned sequences for motion, ghosting, water shimmer, camera stutter and Frame Warp edges. Exact replay comparisons still apply to deterministic passes.

Inspect representative images and every flagged region yourself. Record image paths, findings and untested scenes or hardware. A scene mismatch, dropped rendering, uncertain difference or visual regression disqualifies a performance claim. Promote changes only after both the timing and visual checks pass.

Compare independent scored run directories A and B with a review bound to separate A/A/B frames, local 16x16 heatmaps and MP4 clips. Keep the JSON report private. Reject incomplete legs and mismatched settings. Check per-route p99.9 and hitches per minute at 50 and 100 ms even when the mean improves. Include indoor shadows, day and night city routes, fast-drive at 180 km/h and overcast rain. Require `shader_misses=0` and inspect motion directly.
