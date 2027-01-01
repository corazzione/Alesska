# Shader preparation and cache reuse

Treat three caches separately.

| Layer | What can change it | Evidence |
| --- | --- | --- |
| CPU translation | [Translation key](../../crates/larp-gpu/src/shader_cache.rs), hashed source including `shader_cache.rs` itself, settings and program rules | Prepared shader hits and misses, program keys and DXIL digests |
| Driver pipeline blobs | [Pipeline description and compiled code](../../crates/larp-gpu/src/pipeline/blobs.rs), adapter and driver compatibility | Successful loads, cache refusals and fresh creations |
| Startup manifest | [Manifest identity](../../crates/larp-gpu/src/pipeline/manifest.rs), including executable hash, settings, replacements and adapter bucket | Manifest load, skipped entries and startup timings on a repeat start |

A binary rebuild can change the manifest while preserving driver blobs. Never promise zero recompilation from the list of touched directories. Keep compatible data. Do not clear the player's cache to simulate a cold start.

## Client-side preparation modes and measured bottleneck

The launcher defaults to `prepare_mode = "full"` ([config.rs:206](../../launcher/src-tauri/src/config.rs)); valid modes are `full`, `balanced` and `fast` (`PREPARE_MODES`).

| Mode | Scope | Trade-off |
| --- | --- | --- |
| `full` *(current default)* | Translates shaders and requests driver pipelines for all eligible shaders | Slowest upfront client wait; measured **~18.7 min** (`wall_ms=1,122,764`) on 25,758 shaders / 25,757 pipelines with 8 AMD workers. |
| `balanced` | Compute shaders + previously drawn graphics shaders | Cuts upfront pipeline compile time dramatically while avoiding most compute stutters. |
| `fast` | Translation only (`prepare-shaders` CLI default) | Fastest client prep; graphics pipelines compile lazily on demand. |

Measured client-side `Full` breakdown from a cold AMD RDNA 2 run (`workers=8`):

- `scan_ms`: `1,509 ms` (0.1%)
- `dedup_ms`: `110 ms` (<0.1%)
- `shader_worker_ms`: `1,463,962 ms` (~3.0 min wall across workers, ~16%)
- `pipeline_worker_ms`: `7,450,667 ms` (~15.5 min wall across workers, **~83%**)

Two concrete levers explain why client-side prep is slow on AMD:

1. [config.rs:206](../../launcher/src-tauri/src/config.rs) defaults new installs to `"full"` rather than `"balanced"` (or offering `"fast"` clearly).
2. [translate.rs:925-927](../../apps/larp/src/translate.rs) caps the **entire** translation/prep worker pool to `n.min(8)` on AMD (`amdxc64` crashed when compiling pipelines with more than 8 concurrent threads, `larp #208`), even though only `check_pipeline()` hits `amdxc64`. Gating concurrency strictly around `check_pipeline()` (and keeping translation workers uncapped up to commit headroom) is an open optimization candidate.

## Changing one shader

A bug in one shader is fixed in that shader. The cost for players is small, so it is no reason to postpone the fix.

- A file in `shaders/replace/` changes only the program it names. Everything else stays as it was.
- A change in `crates/larp-shader` needs the translation table regenerated with `shader-manifest` before a release. With a current table, players rebuild only the programs whose output changed.
- Report how many programs change for each vendor. A change that alters most of them means a long preparation for every player and needs the maintainer's approval first.

## Storage layout

New shader and pipeline-blob entries go to two `VODKAPAK` containers *(internal container format magic kept for cache compatibility)*:

| File (under the cache directory) | Owner |
| --- | --- |
| `shaders/shader.pak` | translated shaders (`larp-gpu::shader_cache`) |
| `pipelines/blobs/blobs.pak` | compiled host pipeline blobs (`pipeline::blobs`) |

Each container is an append-only file with a 64-byte payload alignment, a
CRC-32 of every payload in its table of contents, and exactly one writer
thread per file (the `<pak>.lock` file enforces one writer; other processes
read it read-only). A container without an intact footer is recovered to its
previous footer, never truncated, and compacted when dead space passes a
quarter of the file.

The sharded entry files of earlier builds stay readable until they are
imported: at startup, in the background, the pack's writer imports them in
batches, and removes a file only after its entry was flushed and read back
with the same bytes. A damaged file, a read-only pack (another process owns
the writer) or a failed read-back keeps the file for the next run, and the
read path still falls back to it. `LARP_VFS=0` keeps the entry files instead
of the shader pack.

## Before requesting a human playtest

Use the deployed package and the same adapter, working directory, shader replacements, configuration and cache path as the launcher's [child process](../../launcher/src-tauri/src/process.rs). Use the normal launcher save and cache for local handoff. Check disk space and ensure the player is idle.

```powershell
.\alesska.exe prepare-shaders "<game folder>" --prepare-mode full
```

The CLI defaults to translation only (`fast`). `full` requests driver pipelines for eligible shaders. `balanced` uses compute and previously drawn graphics shaders. Note that `alesska.exe run` configures data/cache directories via `LARP_DATA_DIR` and `LARP_CACHE_DIR` env vars rather than `--data` / `--cache` CLI flags.

Capture both output streams. Check exit code, shader and pipeline counts, skips and any reported failures. A successful command with zero containers or zero pipelines cannot prove preparation.

Pass the release ZIP to `scripts/stage-playtest.ps1` and a private report path to `-JsonOut`. One local start must show frame progress, stable startup drain, `0 being made`, `pending_writes=0`, clean exit and no remaining preparation load.

## Release evidence

Pass the package directory, expected `-Profile` and evidence JSON to `scripts/release-check.ps1`. Follow [release collection](../visual-regression.md) for the tracked collector and resume commands. Bind Full preparation, a prime and a distinct warm restart to the exact executables, shader replacements, settings, adapter and cache. Require zero shader misses and refused replacements. Eager mode needs a current manifest hit and positive `manifest_skipped`. Lazy mode needs a positive count of accepted disk loads. Combined queued and disk counts cannot prove reuse.

Verify a real embedded output-key hit and a forced source fallback in both Full and Play. Confirm signature, settings, source and host eligibility including on 8 GB devices. Table presence alone cannot establish reuse. Keep evidence private.
