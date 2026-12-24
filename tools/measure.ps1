# Measures start-up, memory and idle processor use of a release build, in under a minute.
#   powershell -File tools\measure.ps1 -Library C:\path\to\a\demo\home
# Use a demo library (marquee-cli demo). Real libraries work too, but aren't comparable.
param([Parameter(Mandatory)][string]$Library, [int]$Runs = 5, [int]$Idle = 15, [string]$Exe)
$ErrorActionPreference = "Stop"
$env:MARQUEE_HOME = $Library
$env:MARQUEE_REMOTE_LOCAL = "1"
if (Test-Path "$Library\stores.tsv") { $env:MARQUEE_PRETEND_STORES = "$Library\stores.tsv" }
if (-not $Exe) { $Exe = Join-Path $PSScriptRoot "..\target\release\marquee.exe" }
$Exe = (Resolve-Path $Exe).Path
$log = Join-Path $env:TEMP "marquee-timing.txt"
$env:MARQUEE_TIMING = $log
$steps = @{}
function Read-Memory($p) { $p.Refresh(); [pscustomobject]@{ Working = $p.WorkingSet64 / 1MB; Private = $p.PrivateMemorySize64 / 1MB; Cpu = $p.TotalProcessorTime.TotalMilliseconds } }
for ($i = 1; $i -le $Runs; $i++) {
    Remove-Item $log -ErrorAction SilentlyContinue
    $p = Start-Process $Exe -PassThru
    Start-Sleep -Milliseconds 2200
    foreach ($l in Get-Content $log -ErrorAction SilentlyContinue) { $f = $l -split "`t"; if (-not $steps[$f[1]]) { $steps[$f[1]] = @() }; $steps[$f[1]] += [int]$f[0] }
    if ($i -lt $Runs) { [void]$p.CloseMainWindow(); if (-not $p.WaitForExit(3000)) { $p.Kill() }; Start-Sleep -Milliseconds 300 }
}
"Start-up, median of $Runs runs (first run in brackets)"
$steps.GetEnumerator() | Sort-Object { ($_.Value | Sort-Object)[[int][math]::Floor($_.Value.Count / 2)] } | ForEach-Object { $v = $_.Value | Sort-Object; "  {0,5} ms  {1}  ({2})" -f $v[[int][math]::Floor($v.Count / 2)], $_.Key, $_.Value[0] }
Start-Sleep -Seconds 4
$a = Read-Memory $p; Start-Sleep -Seconds $Idle; $b = Read-Memory $p
"App, showing the library:  {0:N1} MB in memory, {1:N1} MB private, {2:N2}% of one core while idle" -f $b.Working, $b.Private, (($b.Cpu - $a.Cpu) / ($Idle * 10))
$g = Get-Process marquee-agent -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq (Join-Path (Split-Path $Exe) "marquee-agent.exe") }
if ($g) { $m = Read-Memory $g; "Helper:  {0:N1} MB in memory, {1:N1} MB private" -f $m.Working, $m.Private }
[void]$p.CloseMainWindow(); if (-not $p.WaitForExit(3000)) { $p.Kill() }
