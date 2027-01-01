# Where an Alesska change belongs

Start at the observable failure. Distinguish the launcher's child process, the runtime (`alesska.exe`), HLE/scheduling hooks, GPU replay, and driver calls before selecting a fix.

| Concern | Start here | Check alongside it |
| --- | --- | --- |
| Launch, config & defaults | [Frontend](../../launcher/src), [launcher config](../../launcher/src-tauri/src/config.rs), [process launcher](../../launcher/src-tauri/src/process.rs) | Standalone CLI in [apps/larp/src/main.rs](../../apps/larp/src/main.rs), `prepare_mode` (`full` / `balanced` / `fast`), persisted defaults and child env overrides |
| Auto-updater & release history | [Updater](../../launcher/src-tauri/src/updater.rs), [history](../../launcher/src-tauri/src/updater/history.rs) | `RELEASE_HOST` allow-list (`git.gtahub.st`), attachment mirrors, SHA-256 verification, release packaging in [scripts/alesska-setup.nsi](../../scripts/alesska-setup.nsi) |
| Game startup & loader | [Application](../../apps/larp/src) and [loader](../../crates/larp-loader/src) | Supported image checks, patch refusal, `MEM_LARGE_PAGES` behavior and clean teardown |
| Subrender scheduling & phase splits | [Subrender](../../apps/larp/src/subrender.rs) | `LARP_P78_SPLIT`, `LARP_SUBRENDER_SKIP_YIELD`, `LARP_LIGHTING_PROF` (`RUN_PHASES_PROF`, `PHASE_TOP_PROF`, `PHASE_TAIL_PROF`), worker/CCD affinity |
| Title-side detours & fast paths | [Title opts](../../apps/larp/src/title_opt.rs), [queue_put](../../apps/larp/src/queue_put.rs), [larp-recomp](../../crates/larp-recomp/src/lib.rs) | `LARP_QUEUE_PUT_YIELD` (`WaitOnAddress` yield hook), surgical recomp (`0x227a320`, `0x3261fd0`), byte-verified patch guards |
| Controls | [GameInput](../../crates/larp-hle/src/modules/gameinput.rs) and its `mnk` module | [Prompt inversion](../../crates/larp-game/src/prompts.rs), seat and layout, held input, focus changes, physical controllers |
| Settings and F10 | [Game settings](../../crates/larp-game/src/settings.rs) and [F10 tabs and labels](../../crates/larp-hle/src/settings/menu/catalog.rs) | [Launcher labels](../../launcher/src/pages/settings/copy.ts), localization, defaults, serialization, live versus restart-only changes |
| Storage and saves | [Service implementations](../../crates/larp-hle/src/modules) | Provider discovery, async completion, shutdown, launcher import and recovery |
| GPU host & submission | [GPU host](../../crates/larp-gpu/src/host.rs), [heapfeed](../../crates/larp-gpu/src/heapfeed.rs), [thin lists](../../crates/larp-gpu/src/list/thin.rs) | Queue ordering, `LARP_CARRIERS`, `LARP_HEAP_DIRECT`, fence completion, `LARP_THIN_TRACE_MS` / `LARP_THIN_OP_PROF`, device removal |
| Draw recording, slabs & descriptors | [Recording](../../crates/larp-gpu/src/draw.rs), [descriptor stage](../../crates/larp-gpu/src/descriptor/stage.rs), [ownedslab](../../crates/larp-gpu/src/ownedslab.rs), [bufobj](../../crates/larp-gpu/src/bufobj.rs) | `LARP_CBV_SCRATCH_REUSE`, `LARP_COPY_SLAB_BINS`, `LARP_OBJECT_DIRECT`, `Source::CachedOwn`, `Mine` retained `FrameSet`s, `LARP_BIND_PROF` / `LARP_BL_PROF` |
| Pipelines, driver cache & shader prep | [Translate](../../apps/larp/src/translate.rs), [prepare](../../apps/larp/src/translate/prepare.rs), [pipeline make](../../crates/larp-gpu/src/pipeline/make.rs), [drivercache](../../crates/larp-gpu/src/drivercache.rs) | Manifest/blob reuse, AMD `amdxc64` compile-worker cap (`larp #208` at `translate.rs:925`), `LARP_DRIVER_CACHE_TRIM`, shader pack VFS |
| Translation and replacements | [Translator](../../crates/larp-shader/src) and [replacement sources](../../shaders/replace) | Offline and live pipelines, adapter selection, wave width, manifest and packaging |

Follow a value through the caller, conversion, consumer and fallback. A setting that appears in the launcher can still be overridden by the child environment. A displayed key can differ from a routed virtual button. A warm shader translation can still require driver work.

Read [testing](testing.md), [performance](performance.md), [shader cache](shader-cache.md), [regressions](regressions.md) or [engineering lessons](../engineering/lessons.md) as needed.
