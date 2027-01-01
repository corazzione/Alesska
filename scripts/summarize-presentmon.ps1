#Requires -Version 7.2
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$CsvPath,
    [Parameter(Mandatory)][int]$ProcessId,
    [string]$OutputPath,
    [switch]$FrameTypeRequested
)

$ErrorActionPreference = 'Stop'
$rows = @(Import-Csv -LiteralPath $CsvPath | Where-Object { $_.ProcessID -eq [string]$ProcessId })
if (-not $rows.Count) { throw 'No PresentMon frames found for the selected process.' }

function Get-CaptureMetric([object[]]$Rows, [string]$Name) {
    $values = @($Rows | ForEach-Object {
        $number = 0.0
        if ([double]::TryParse($_.$Name, [Globalization.NumberStyles]::Float, [Globalization.CultureInfo]::InvariantCulture, [ref]$number) -and [double]::IsFinite($number) -and $number -ge 0) { $number }
    } | Sort-Object)
    if (-not $values.Count) { return $null }
    [ordered]@{
        samples = $values.Count
        mean = [Math]::Round(($values | Measure-Object -Average).Average, 3)
        p95 = $values[[Math]::Max(0, [int][Math]::Ceiling(0.95 * $values.Count) - 1)]
        p99 = $values[[Math]::Max(0, [int][Math]::Ceiling(0.99 * $values.Count) - 1)]
    }
}

$metrics = [ordered]@{}
foreach ($name in @('MsCPUBusy', 'MsCPUWait', 'MsGPUTime', 'MsGPUBusy', 'MsGPUWait', 'MsGPULatency', 'DisplayLatency', 'DisplayedTime')) {
    if ($rows[0].PSObject.Properties.Name -contains $name) { $metrics[$name] = Get-CaptureMetric $rows $name }
}
$types = [ordered]@{}
if ($rows[0].PSObject.Properties.Name -contains 'FrameType') {
    foreach ($group in $rows | Group-Object FrameType) { $types[$group.Name] = $group.Count }
}
$summary = [ordered]@{
    diagnosticOnly = $true
    scope = 'captured target process lifetime; may include menus and loading'
    frameTypeRequested = [bool]$FrameTypeRequested
    rows = $rows.Count
    frameTypes = $types
    metrics = $metrics
} | ConvertTo-Json -Depth 6

if ($OutputPath) {
    $stream = [IO.File]::Open($OutputPath, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
    try {
        $writer = [IO.StreamWriter]::new($stream, [Text.UTF8Encoding]::new($false))
        try { $writer.Write($summary) } finally { $writer.Dispose() }
    } finally { $stream.Dispose() }
} else {
    $summary
}
