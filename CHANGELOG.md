# Changelog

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
