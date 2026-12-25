# Credits & Attribution

Alesska is a collaborative continuation built on top of open community projects. None of this exists as solo work — credit belongs to the original authors and contributors whose engineering made the runtime, shaders, launcher, and diagnostics possible.

## Core Lineage & Upstream Projects

- **VODKA** (`skuza` / `skuza-oss/vodka`, `git.gtahub.st/skuza/vodka`) — foundational Windows x64 fork, Tauri launcher architecture, runtime updater, shader pack verification, and release engineering.
- **`larpcity/larp`** — original Xbox Series compatibility layer and core HLE/GPU/shader-translation architecture.
- **`larp-more-better`** — CPU and rendering optimizations, Reflex queue tuning, ray reconstruction clamping, and scheduling research.
- **`VGLALALA/vodka-rdna`** — AMD RDNA optimizations, D3D12MA pool-lock sharding, texture fast-placement, and view-mirror improvements.
- **`PengVIn`** (`joshdude/PengVIn`) — Linux launcher shell patterns and log/bus references.
- **VIrage** (`VIrage-bench/VIrage`) — automated frame-time benchmarking runner.
- **VISE** — plugin and Luau scripting ecosystem supported by the Mods tab.
- **Darner** (`trustno1/Darner`) — post-processing and format documentation references.

## Third-Party Libraries, Fonts & Runtimes

- **D3D12 Memory Allocator (D3D12MA)** — AMD (`crates/larp-gpu/d3d12ma/LICENSE.txt`, `NOTICES.txt`)
- **NVIDIA Image Scaling (NIS)** — NVIDIA (`crates/larp-gpu/src/nis/LICENSE.txt`)
- **Archivo font** — Omnibus-Type, SIL OFL (`crates/larp-overlay/assets/OFL.txt`)
- **VI-Ultrawide** — ultrawide/aspect patching credits (`crates/larp-ultrawide/CREDITS.txt`)
- **Direct3D 12 Agility SDK** — Microsoft (downloaded directly from NuGet by the user via Runtimes)
- **SDL3** — libsdl-org (downloaded directly from GitHub Releases via Runtimes)
- **NVIDIA DLSS / Ray Reconstruction / Streamline / Reflex 2 Frame Warp / INT8 / Neural Rendering** — downloaded directly from upstream releases with SHA-256 verification
- **AMD FidelityFX SDK 2.4.0** — AMD (downloaded directly from GPUOpen via Runtimes)
- **Intel XeSS SDK 3.0.2** — Intel (downloaded directly from Intel GitHub via Runtimes)
- **Universal MFG-Unlocker 1.7.3** — `dashdogy` (downloaded directly from GitHub Releases via Runtimes)

## Individual Contributors

Commit history on `main` preserves original authorship across all upstream and community commits. Individual PR references inside source files (including `vodka-rdna`, `larp-more-better`, `larpcity/larp`, and `skuza-oss/vodka` contributors) are kept intact to preserve full provenance.

## Alesska Maintenance

- **Maintainer:** Markus Corazzione (`Corazzione`) — [git.gtahub.pk/Corazzione/Alesska](https://git.gtahub.pk/Corazzione/Alesska) · [Ko-fi](https://ko-fi.com/corazoniv)
