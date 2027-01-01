# PresentMon diagnostics

Use PresentMon for an additional diagnostic pass when investigating CPU waits,
GPU busy time or presentation behavior. ETW capture can affect performance.
Keep the regular benchmark passes free of PresentMon for milestone decisions.

## Run a capture

Install PowerShell 7.2 or newer and obtain the standalone x64 console executable
from the [official PresentMon releases](https://github.com/GameTechDev/PresentMon/releases).
The local validation used PresentMon 2.6.1. No driver or service is installed by
this script. PresentMon may require an elevated terminal to start an ETW session.

~~~powershell
pwsh -File .\scripts\profile-presentmon.ps1 `
  -PresentMonPath 'C:\Tools\PresentMon-2.6.1-x64.exe' `
  -BenchScript 'C:\Bench\run-benchmark.ps1' `
  -CoreExe 'C:\Alesska\alesska.exe' `
  -OutDir 'C:\Bench\presentmon-new-run' `
  -TrackFrameType
~~~

The benchmark script must accept `CoreExe` and `OutDir`; pass additional
parameters through `-BenchParameters`. Use a fresh output directory for each run.
The wrapper attaches to the verified executable and stops its unique ETW session
after the benchmark. The wrapper saves the raw `presentmon.csv`, benchmark output and
`presentmon-summary.json`.

The summary covers the target process after capture attaches. It may include
loading screens and menus, so it should not be compared directly with flight-only
benchmark frame statistics. If no frames are captured, check ETW permissions and
run from an elevated terminal when required.
An existing CSV can also be summarized without starting a capture.

~~~powershell
pwsh -File .\scripts\summarize-presentmon.ps1 -CsvPath 'C:\Bench\presentmon.csv' -ProcessId 1234
~~~

Use `-OutputPath` to create a new JSON file. Existing files are never overwritten.

Frame type tracking is optional and depends on application or driver support.
An `Application` label alone does not establish that generated frames were absent.
Do not share raw captures without reviewing them for system information.
