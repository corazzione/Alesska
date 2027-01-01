#Requires -Version 7.2
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$PresentMonPath,
    [Parameter(Mandatory)][string]$BenchScript,
    [Parameter(Mandatory)][string]$CoreExe,
    [Parameter(Mandatory)][string]$OutDir,
    [hashtable]$BenchParameters = @{},
    [switch]$TrackFrameType
)

$ErrorActionPreference = 'Stop'
$PresentMonPath = (Resolve-Path -LiteralPath $PresentMonPath).Path
$CoreExe = (Resolve-Path -LiteralPath $CoreExe).Path
$BenchScript = (Resolve-Path -LiteralPath $BenchScript).Path
$processName = [IO.Path]::GetFileNameWithoutExtension($CoreExe)
$existing = @(Get-Process -Name $processName -ErrorAction SilentlyContinue)
if ($existing.Count) { throw "A process named $processName is already running. Capture was not started." }
New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
$OutDir = (Resolve-Path -LiteralPath $OutDir).Path
$csv = Join-Path $OutDir 'presentmon.csv'
if (Test-Path -LiteralPath $csv) { throw 'Capture output already exists. Use a new output directory.' }
$session = 'Alesska-' + [guid]::NewGuid().ToString('N')

$watcher = Start-Job -ScriptBlock {
    param($exe, $core, $csvPath, $sessionName, $trackType)
    $ErrorActionPreference = 'Stop'
    $deadline = [DateTime]::UtcNow.AddMinutes(15)
    $target = $null
    while ([DateTime]::UtcNow -lt $deadline -and -not $target) {
        $target = Get-Process -Name ([IO.Path]::GetFileNameWithoutExtension($core)) -ErrorAction SilentlyContinue |
            Where-Object { try { $_.Path -eq $core } catch { $false } } | Select-Object -First 1
        if (-not $target) { Start-Sleep -Milliseconds 200 }
    }
    if (-not $target) { throw 'Benchmark process was not observed before the capture timeout.' }
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = $exe
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    foreach ($arg in @('--process_id', "$($target.Id)", '--output_file', $csvPath, '--session_name', $sessionName, '--no_console_stats', '--no_track_input', '--terminate_on_proc_exit')) {
        $start.ArgumentList.Add($arg)
    }
    if ($trackType) { $start.ArgumentList.Add('--track_frame_type') }
    $capture = [Diagnostics.Process]::Start($start)
    $stdout = $capture.StandardOutput.ReadToEndAsync()
    $stderr = $capture.StandardError.ReadToEndAsync()
    if (-not $capture.WaitForExit(1200000)) {
        $capture.Kill()
        $capture.WaitForExit()
        throw 'PresentMon capture exceeded the 20-minute limit.'
    }
    [pscustomobject]@{ ProcessId = $target.Id; ExitCode = $capture.ExitCode; Output = $stdout.GetAwaiter().GetResult(); Error = $stderr.GetAwaiter().GetResult() }
} -ArgumentList $PresentMonPath, $CoreExe, $csv, $session, ([bool]$TrackFrameType)

$benchFinished = $false
try {
    $parameters = @{} + $BenchParameters
    $parameters['CoreExe'] = $CoreExe
    $parameters['OutDir'] = Join-Path $OutDir 'benchmark'
    & $BenchScript @parameters
    $benchFinished = $true
} finally {
    # Allow PresentMon to drain buffered events before stopping its session.
    if ($benchFinished -and $watcher.State -eq 'Running') {
        $null = Wait-Job -Job $watcher -Timeout 15
    }
    if ($watcher.State -eq 'Running') {
        & $PresentMonPath --session_name $session --terminate_existing_session 2>&1 | Out-Null
    }
    if (-not (Wait-Job -Job $watcher -Timeout 30)) {
        Stop-Job -Job $watcher
        Write-Warning 'PresentMon watcher did not finish; capture may be incomplete.'
    }
    $captureResult = Receive-Job -Job $watcher -ErrorAction Continue
    Remove-Job -Job $watcher -Force
}
if ($captureResult) {
    $captureResult | ConvertTo-Json -Depth 3 | Set-Content -LiteralPath (Join-Path $OutDir 'presentmon-run.json') -Encoding utf8
}
if (-not $captureResult -or $captureResult.ExitCode -ne 0 -or -not (Test-Path -LiteralPath $csv)) {
    throw "PresentMon did not produce a valid capture. Exit code: $($captureResult.ExitCode). $($captureResult.Error) $($captureResult.Output)"
}


$targetId = [int]$captureResult.ProcessId
$summaryScript = Join-Path $PSScriptRoot 'summarize-presentmon.ps1'
& $summaryScript -CsvPath $csv -ProcessId $targetId -OutputPath (Join-Path $OutDir 'presentmon-summary.json') -FrameTypeRequested:$TrackFrameType
Write-Host "PresentMon diagnostic capture: $csv"
