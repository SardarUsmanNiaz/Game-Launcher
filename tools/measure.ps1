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
# What Task Manager's Memory column shows
function Read-Own($p) { $q = "Win32_PerfRawData_PerfProc_Process"; $r = Get-CimInstance $q -Filter "IDProcess=$($p.Id)" -Property WorkingSetPrivate; [double]$r.WorkingSetPrivate / 1MB }
function Read-Memory($p) { $p.Refresh(); [pscustomobject]@{ Working = $p.WorkingSet64 / 1MB; Private = $p.PrivateMemorySize64 / 1MB; Cpu = $p.TotalProcessorTime.TotalMilliseconds } }
for ($i = 1; $i -le $Runs; $i++) {
    Remove-Item $log -ErrorAction SilentlyContinue
    $p = Start-Process $Exe -PassThru
    Start-Sleep -Milliseconds 2200
    foreach ($l in Get-Content $log -ErrorAction SilentlyContinue) { $f = $l -split "`t"; if (-not $steps[$f[1]]) { $steps[$f[1]] = @() }; $steps[$f[1]] += [double]::Parse($f[0], [Globalization.CultureInfo]::InvariantCulture) }
    if ($i -lt $Runs) { [void]$p.CloseMainWindow(); if (-not $p.WaitForExit(3000)) { $p.Kill() }; Start-Sleep -Milliseconds 300 }
}
"Start-up, median of $Runs runs (first run in brackets)"
$steps.GetEnumerator() | Where-Object { $_.Key -notlike "took:*" } | Sort-Object { ($_.Value | Sort-Object)[[int][math]::Floor($_.Value.Count / 2)] } | ForEach-Object { $v = $_.Value | Sort-Object; "  {0,5:N0} ms  {1}  ({2:N0})" -f $v[[int][math]::Floor($v.Count / 2)], $_.Key, $_.Value[0] }
"Work, median"
$steps.GetEnumerator() | Where-Object { $_.Key -like "took:*" } | Sort-Object Key | ForEach-Object { $v = $_.Value | Sort-Object; "  {0,7:N1} ms  {1}" -f $v[[int][math]::Floor($v.Count / 2)], $_.Key.Substring(6) }
Start-Sleep -Seconds 4
$a = Read-Memory $p; Start-Sleep -Seconds $Idle; $b = Read-Memory $p
"App, showing the library:  {0:N1} MB in Task Manager, {1:N1} MB with shared parts, {2:N2}% of one core while idle" -f (Read-Own $p), $b.Working, (($b.Cpu - $a.Cpu) / ($Idle * 10))
$g = Get-Process marquee-agent -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq (Join-Path (Split-Path $Exe) "marquee-agent.exe") }
if ($g) { $m = Read-Memory $g; "Helper:  {0:N1} MB in Task Manager, {1:N1} MB with shared parts" -f (Read-Own $g), $m.Working }
[void]$p.CloseMainWindow(); if (-not $p.WaitForExit(3000)) { $p.Kill() }
