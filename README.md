<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/alesska-lockup.svg" />
    <source media="(prefers-color-scheme: light)" srcset="docs/brand/alesska-lockup-dark.svg" />
    <img alt="Alesska" src="docs/brand/alesska-lockup.svg" width="360" />
  </picture>
</p>

<p align="center">
  <strong>Play beyond the baseline.</strong><br />
  Easy Windows x64 launcher and runtime focused on stability, measurable performance, and simple setup.
</p>

<p align="center">
  <a href="https://git.gtahub.pk/Corazzione/Alesska/releases"><img alt="Release" src="https://img.shields.io/badge/release-v1.0.0-8B5CF6?style=flat-square" /></a>
  <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%20x64-151221?style=flat-square&amp;labelColor=302A40" />
  <a href="https://git.gtahub.pk/Corazzione/Alesska/src/branch/main/LICENSE"><img alt="License" src="https://img.shields.io/badge/license-GPL--3.0--or--later-67E8F9?style=flat-square&amp;labelColor=151221" /></a>
  <a href="https://ko-fi.com/corazoniv"><img alt="Support on Ko-fi" src="https://img.shields.io/badge/Ko--fi-corazoniv-FF5A16?style=flat-square&amp;labelColor=151221" /></a>
</p>

<p align="center">
  <a href="https://git.gtahub.pk/Corazzione/Alesska/src/branch/main/docs/README.pt-BR.md">Português (Brasil)</a> ·
  <a href="https://git.gtahub.pk/Corazzione/Alesska/src/branch/main/CREDITS.md">Credits</a> ·
  <a href="https://git.gtahub.pk/Corazzione/Alesska/src/branch/main/CHANGELOG.md">Changelog</a> ·
  <a href="https://git.gtahub.pk/Corazzione/Alesska/releases">Releases</a> ·
  <a href="https://git.gtahub.pk/Corazzione/Alesska/issues">Issues</a> ·
  <a href="https://ko-fi.com/corazoniv">Ko-fi</a>
</p>

---

> [!CAUTION]
> **Official downloads only:** get Alesska strictly from **[git.gtahub.pk/Corazzione/Alesska/releases](https://git.gtahub.pk/Corazzione/Alesska/releases)**. Never download repacks or executables from random links.

**No game files included.** This repository and its releases contain **zero** game files, game code, game assets, saves, caches, or proprietary SDK binaries. Supply your own copy of the Xbox Series title. Alesska is an independent community project, unrelated to the game's developer or publisher.

## How to install (Quick & Easy)

Choose **either** the guided installer (best for most players) **or** the portable ZIP.

### Option 1 — Easy Windows Installer (Recommended)

1. Go to **[Releases](https://git.gtahub.pk/Corazzione/Alesska/releases)** and download **`Alesska-Setup.exe`**.
2. Double-click **`Alesska-Setup.exe`** — no administrator password needed.
3. On the components screen, keep **Desktop Shortcut** and **Start Menu Shortcut** checked (recommended for easy access, or uncheck either one).
4. Click **Install**.
5. Leave **Launch Alesska** checked and click **Finish**.

### Option 2 — Portable ZIP (No installer)

1. Go to **[Releases](https://git.gtahub.pk/Corazzione/Alesska/releases)** and download **`alesska-win64.zip`**.
2. Right-click **`alesska-win64.zip`** → **Extract All…** and choose a regular folder **outside** your game folder (for example, `C:\Games\Alesska`).
   - Do **not** run it from inside the ZIP window.
3. Open the extracted folder and double-click **`Alesska-Launcher.exe`**.
4. Want a shortcut? Inside the launcher, open **Settings → Launcher** and create a Desktop shortcut in one click.
   - To keep all launcher settings inside the same folder (portable mode), create an empty file named `alesska-portable.txt` next to `Alesska-Launcher.exe`.

## First-time setup (3 simple steps)

1. **Pick your game folder:** when Alesska opens, select the folder where `game_scarlett_master.exe` is located.
2. **Download required runtimes:** open the **System** tab → **Runtimes** and click **Install recommended**. Alesska automatically downloads and verifies Agility SDK, SDL3, and upscaling components for your graphics card.
3. **Click Play:** go back to the **Play** tab and press **Play**.

## Shortcuts inside the game

| Key | What it does |
| --- | --- |
| **F9** | Show / switch / hide the **Alesska** FPS & frame-time overlay (Compact → Full graph → Off). |
| **F10** | Open the live in-game settings menu (Graphics, Display, Controls, DualSense, Advanced). |
| **F11** | Dismiss or toggle performance alerts. |
| **F7** | Switch first-person camera on/off (when enabled on supported builds). |

## What do I need?

- **Windows 10 or 11 (64-bit)** and a modern CPU with AVX2 (`x86-64-v3`).
- **Graphics card (8 GB+ VRAM recommended):** **NVIDIA RTX** (recommended) or **AMD Radeon RX 6000+ (RDNA 2+)** with Direct3D 12 Enhanced Barriers & Shader Model 6.6.
  - AMD Radeon support is experimental — if a driver crashes on first try, turn FSR and frame generation off in **Settings → Graphics**.
- **WebView2 Runtime:** already preinstalled on Windows 11 and updated Windows 10 (if missing, install Microsoft Edge WebView2 Evergreen Runtime).

## Troubleshooting for beginners

- **Windows SmartScreen warning:** because Alesska is an independent open-source build without a paid EV certificate, Windows may show *"Windows protected your PC"*. Verify you downloaded it from the official GTA Hub link above, then click **More info → Run anyway**.
- **Black screen or crashes right at start:** open **System** inside the launcher and check any yellow/red warning (especially **pagefile / virtual memory** and **graphics driver**). Click **Recheck all** after fixing.
- **Game feels stuttery at first:** shaders compile during the first minutes of play (*"Preparing shaders"* appears on the F9 overlay). Stutters ease automatically once ready.

<details>
<summary><strong>Advanced: SHA-256 verification & Command Line</strong></summary>

Verify your downloaded file against `SHA256SUMS.txt` from the same release:

```powershell
Get-FileHash -Algorithm SHA256 .\Alesska-Setup.exe
Get-FileHash -Algorithm SHA256 .\alesska-win64.zip
```

Run directly without the GUI launcher:

```powershell
.\scripts\get-runtimes.ps1 -Components D3D12,DLSS,Streamline,MFG,FSR,SDL3
$env:LARP_RESOLUTION = '1920x1080'
$env:LARP_FRAME_RATE = '60'
.\alesska.exe run 'F:\Games\Xbox Series Title\game_scarlett_master.exe' --execute --console series-s
```

Run `.\alesska.exe config` to inspect resolved data and cache directories. Experimental Linux instructions live in [linux/README.md](linux/README.md).
</details>

## Built with the community

Alesska stands on open community engineering rather than solo work. Credits for upstream projects, contributors, and third-party libraries are listed in [CREDITS.md](CREDITS.md).

## Visual identity

| Token | Hex | Role |
| --- | --- | --- |
| Alesska Violet | `#8B5CF6` | Brand accent and active states |
| Action Lilac | `#A78BFA` | Primary actions on dark surfaces |
| Launch Cyan | `#67E8F9` | Focus ring and launch arrow detail |
| Night | `#0A0713` | Base background |
| Elevated | `#151221` | Panels and navigation |
| Text | `#F5F3FF` | Primary typography |

## Support & License

Support ongoing builds, compatibility testing, and release hosting on [Ko-fi (corazoniv)](https://ko-fi.com/corazoniv). Report bugs with redacted diagnostics in [Issues](https://git.gtahub.pk/Corazzione/Alesska/issues).

Licensed under **GPL-3.0-or-later** — see [LICENSE](LICENSE).
