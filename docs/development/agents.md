# How we use agents

Start with [CONTRIBUTING.md](../../CONTRIBUTING.md) and this guide. Optional `AGENTS.md` / `CLAUDE.md` files are not checked into this repository; put machine paths, preferred reviewers, local install details, benchmark harnesses and private operational procedures in ignored `AGENTS.local.md` (or private folders outside the repository). Never include local paths, raw playtest logs, tokens or credentials in prompts to external contributors or release packages.

## Repositories and remotes

| Role | Repository | Notes |
| --- | --- | --- |
| Primary (Forgejo) | `git.gtahub.st/Corazzione/Alesska` | Canonical API host used by the launcher updater (`updater.rs`). Alias `git.gtahub.pk` redirects to `git.gtahub.st`. |
| Mirror (GitHub) | `github.com/corazzione/Alesska` | Public mirror for releases and external review. |
| Upstream references | `skuza/vodka`, `ka1qux/clancy-larp`, `larp-more-better/larp-more-better` | Inspect diffs before porting; keep license and attribution notes intact. |

## Choose the smallest workflow

Read the relevant `SKILL.md` in [.agents/skills](../../.agents/skills) if your client does not discover repository skills. The ten general workflows are adapted from [tstack](https://github.com/t3dotgg/tstack/tree/1b7c50ecfdd85154180fa0282a75a7f635ea451e) under its [MIT notice](../../.agents/skills/TSTACK-LICENSE.txt).

| Request | Skill |
| --- | --- |
| Resume or inherit work | `catch-up` summarizes, `modernize` checks relevance, `takeover` continues the original goal with author credit |
| Handle a report or fork | `contribution-triage` checks eligibility, `vodka-investigate` traces a report, `vodka-upstream` compares source revisions |
| Verify behavior | `verify-fix`, `vodka-shader-review`, `vodka-benchmark` |
| Get an independent opinion | `sol-loop` for one bounded review, `council` routes to `vodka-council` for an explicitly requested panel |
| Prepare and follow a PR | `file-pr`, `leaving-pr-comments`, `babysit-pr` |
| Deliver a change | `full-stop` leaves the merge to a human. `full-send` also handles a specifically authorized merge. |
| Prepare a release or test | `vodka-release`, `vodka-playtest`, `vodka-cleanup` |

*(Some skill folders still carry legacy `vodka-*` names; apply them to Alesska binaries, remotes and paths.)*

A workflow name never grants permission to publish, merge, push, delete, overwrite or contact others. Require explicit maintainer confirmation before irreversible actions.

## Multi-agent dispatch and ownership lanes

When running multiple agents in parallel, assign **disjoint write ownership** by lane and isolate code edits with separate git branches or worktrees. Never let two agents edit the same file simultaneously.

| Lane | Primary owned paths | Forbidden overlap / cautions | Typical verification |
| --- | --- | --- | --- |
| **A — Subrender & phase scheduling** | `apps/larp/src/subrender.rs`, `apps/larp/src/title_opt.rs` | Do not touch `crates/larp-gpu` recording or launcher files. Watch `PHASE_TAIL_PROF` makespan (`tail_gap`) and phase order. | `cargo test -p larp --bin alesska subrender` |
| **B — HLE wait / queue hooks** | `apps/larp/src/queue_put.rs`, `crates/larp-hle/src/modules/` | Coordinate with Lane A on `apps/larp/src/run.rs` / `main.rs` wiring only. Preserve ordering and atomic memory semantics. | `cargo test -p larp --bin alesska queue_put` |
| **C — GPU recording & descriptors** | `crates/larp-gpu/src/draw.rs`, `crates/larp-gpu/src/descriptor/stage.rs`, `crates/larp-gpu/src/ownedslab.rs`, `crates/larp-gpu/src/bufobj.rs` | Separate from `list/thin.rs` unless coordinated. Re-check visual diffs and VRAM after descriptor/slab changes. | `cargo test -p larp-gpu --lib descriptor::stage` / `draw` |
| **D — Thin lists & host submission** | `crates/larp-gpu/src/list/thin.rs`, `crates/larp-gpu/src/host.rs`, `crates/larp-gpu/src/heapfeed.rs` | Do not split thin chunks blindly (see [ENG-0007](../engineering/lessons.md)). Preserve submission ordering and fence lifetime. | `cargo test -p larp-gpu --lib list::thin` |
| **E — Shaders, pipelines & client prep** | `apps/larp/src/translate.rs`, `apps/larp/src/translate/prepare.rs`, `crates/larp-gpu/src/pipeline/`, `crates/larp-gpu/src/drivercache.rs`, `crates/larp-shader/`, `shaders/replace/` | Mind AMD `amdxc64` compile-worker crash cap (`larp #208` in `translate.rs:925`). Any `crates/larp-shader` change impacts player cache invalidation. | `cargo test -p larp --bin alesska translate`, `cargo test -p larp-gpu --lib pipeline` |
| **F — Launcher, updater & installer** | `launcher/src/`, `launcher/src-tauri/src/`, `scripts/alesska-setup.nsi` | Keep `updater.rs` host allow-lists strict (`git.gtahub.st` + explicit mirror rules). Check VC++ 2015–2022 x64 & WebView2 assumptions. | `.\scripts\check.ps1 -Scope Launcher` |
| **G — Docs & regression index** | `docs/`, `scripts/regressions.mjs` | Never rewrite historical entries in [lessons.md](../engineering/lessons.md) (append-only). Keep repo docs free of private machine paths and logs. | `node --test scripts/tests/pr-regressions.test.mjs` |

### Hardware and benchmark mutex

1. **One owner at a time** for the Cargo release build target, the game process, and GPU benchmarks.
2. **No concurrent `cargo build`, `cargo test`, indexing or git-heavy jobs** while a benchmark or VIrage pass is running — CPU/IO contention contaminates frame-time tails and invalidates the run.
3. **One variable per scored A/B run.** Record base SHA, candidate SHA, compiler flags, env overrides, route/preset, and complete summary metrics. Never bundle multiple performance changes before measuring each isolated delta.
4. **Revert promptly** when a measured candidate regresses FPS or frame-time tails (record the outcome in [lessons.md](../engineering/lessons.md) as a new entry so later agents do not re-try it).

### Worker handoff contract

Every agent finishing a task hands back:

```text
Lane / branch / commit SHA:
Owned files changed:
Hypothesis / root cause:
Exact verification commands & pass/fail counts (include skipped/broken targets):
Benchmark delta (if hardware run): FPS avg | p50 | p95 | p99 | hitches | errors
Visual / ordering risks & untested hardware:
Recommended next step (or "revert / do not retry" with reason):
```

## Choose the next verification step

Run `node scripts/pr-queue.mjs` with Node 24.2+ and an authenticated GitHub CLI from a trusted checkout. Use `--json` for the full inventory. Set `GITHUB_REPOSITORY=corazzione/Alesska` (or the target fork) so it does not fall back to the upstream default. The [daily digest](../../.github/workflows/pr-queue.yml) uses the underlying metadata reader on the default branch and writes only a workflow summary. Use the local command for peer coverage and omitted match counts.

1. Start with a reported failure or a change awaiting a workflow decision. Check shared issues for overlapping fixes before requesting more work.
2. Open the run and confirm the repository, exact head and current diff. `ACTION_REQUIRED` can indicate approval is pending. Review workflow, dependency and build changes before running anything. Keep untrusted code off personal machines and privileged runners.
3. Use [the regression index](regressions.md) and [testing guide](testing.md) to choose scoped checks for the changed paths. Record the head SHA, failing control, candidate result and outstanding hardware evidence. If multiple patches were tested together, isolate each before crediting a result.

Inspect changes under `.github/` and incomplete file lists manually. Pairwise shared paths, blob hashes, shader identifiers and open issues indicate `possibleOverlap` only. Review the actual diff for equivalence.

## Offline policy checks

The disclosure checker and size and limits helpers are exercised only by [offline tests](../../evals/README.md). No action enforces those policies or writes to PRs. The [trust list](../../.github/VOUCHED.td) is input to policy tests only.

## Private task outcomes

Connect a trusted task host's terminal callback to `node scripts/outcomes.mjs --terminal` on stdin, or import `finishOperation` from that module. Send one JSON object per completed operation. Keep the outcomes file path (`VODKA_OUTCOMES_PATH`, legacy env var name) on private storage outside the repository. Supply `actor.model` and `actor.harness` from execution metadata or set `VODKA_MODEL` and `VODKA_HARNESS`. Use a stable opaque `operationKey`, the original full subject revision even for a later revert, and the SHA-256 of the private evidence. Never send prompts, reports, reviewer names or credentials.

```json
{
  "terminal": true, "operation": "review", "operationKey": "review-2",
  "task": "repo/pr/42", "revision": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
  "actor": {"model": "example", "harness": "example"},
  "disposition": "rejected", "verification": "passed",
  "evidenceSha256": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
}
```

Use `implementation` or `review` with an explicit `accepted` or `rejected` disposition, and `revert` with `reverted` only after the revert completes. Other dispositions remain `unknown`. Retries of the same operation and disposition are idempotent.
