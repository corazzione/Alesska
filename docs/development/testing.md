# Verification

Start with a failure that distinguishes the original behavior from the proposed fix. Write down the observed result and an unaffected case. Preserve evidence even when the narrow reproduction is temporary. Keep durable regression coverage for likely recurrences, data loss, queue ordering, compatibility and other high-consequence failures. Use deterministic clocks and synchronization for races.

Note: optional `AGENTS.md` / `CLAUDE.md` files referenced by older notes are not present in the repository root; keep local machine commands and paths in ignored `AGENTS.local.md`.

## Scoped checks (PowerShell)

Use PowerShell syntax (`;`, not bash `&&` on older Windows PowerShell 5.1; `$env:VAR="value"` instead of `VAR=value cmd`).

| Change | Check |
| --- | --- |
| `apps/larp` unit tests *(use `--bin alesska`)* | `cargo test --locked -p larp --bin alesska queue_put` / `subrender` / `translate` |
| `larp-gpu` unit tests | `cargo test --locked -p larp-gpu --lib descriptor::stage` / `draw` / `list::thin` / `pipeline::make` / `drivercache` |
| One runtime area example | `cargo test --locked -p larp-gpu --lib tile_copy_tests` |
| Runtime and CLI | `.\scripts\check.ps1 -Scope Runtime` |
| Launcher | `.\scripts\check.ps1 -Scope Launcher` installs locked dependencies, runs frontend tests and builds the UI before Tauri tests. |
| Packaging | `.\scripts\tests\build-release.ps1` uses temporary fixtures. |
| Agent workflows & regression index | `node --test scripts/tests/pr-*.test.mjs evals/*.test.mjs` with Node 24. See [agent evaluations](../../evals/README.md). |
| Integrated candidate | `.\scripts\check.ps1` plus packaging and any relevant hardware checks. |

> **Known pre-existing issue:** `cargo test -p larp` without `--bin alesska` fails to compile `apps/larp/tests/shader_output.rs` (`CARGO_BIN_EXE_vodka` not defined). Always confirm the printed libtest summary shows non-zero `passed` (a stale filter can exit 0 with `0 passed`).

## Release build flags

The workspace [Cargo.toml](../../Cargo.toml) release profile defaults to `lto = "fat"` and `codegen-units = 1` for shipping releases. For fast iterative A/B benchmark builds in PowerShell (keep **both** control and candidate identical):

```powershell
$env:CARGO_PROFILE_RELEASE_LTO = "thin"
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = "16"
$env:RUSTFLAGS = "-C target-cpu=x86-64-v3"
cargo build --locked --release -p larp --bin alesska
```

**Never pass `-C target-cpu=znver3`** (see [ENG-0005](../engineering/lessons.md)).

## Running `alesska.exe` directly

`alesska.exe run` expects data and cache locations via environment variables, **not** `--data` / `--cache` CLI flags:

```powershell
$env:LARP_DATA_DIR = "<data dir>"
$env:LARP_CACHE_DIR = "<cache dir>"
$env:LARP_SHADER_REPLACE = "<shader-replace dir>"
.\target\release\alesska.exe run --execute --console series-s "<game exe>"
```

When parsing runtime logs (such as `victory.log`) with regexes, strip ANSI escape sequences (`\x1b\[[0-9;]*m`) first.

Use the pinned toolchain and locked dependencies. Add `--offline` when dependencies are available. Keep separate Cargo targets per checkout. Never run Cargo builds or tests concurrently with live GPU benchmarks.

For a user-facing change walk the real interaction when authorized. Test keyboard, focus, persistence, localized layout and the next action after the change. Use an isolated test profile. For saves, preserve the previous committed version across injected failure and shutdown. For hardware-specific work, report adapters exercised and the limitations of synthetic tests.

A reviewer should be able to reproduce the claim from the PR alone. Include commands, before and after observations, evidence and a short account of what was not tested.
