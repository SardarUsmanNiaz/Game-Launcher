# Builds everything for release and makes the installer and the portable zip in dist\.
#   powershell -File tools\package.ps1            add -SkipBuild to pack what's already built
param([switch]$SkipBuild)
$ErrorActionPreference = "Stop"
$root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Set-Location $root
$version = [regex]::Match((Get-Content Cargo.toml -Raw), 'version = "([\d.]+)"').Groups[1].Value
$knowledge = "data\knowledge.db"
if (-not $SkipBuild) {
    cargo build --release --workspace
    if ($LASTEXITCODE -ne 0) { throw "The build failed." }
}
if (-not (Test-Path $knowledge)) {
    # The database of known games is compiled from the Ludusavi manifest.
    New-Item -ItemType Directory -Force data | Out-Null
    $yaml = Join-Path $env:TEMP "ludusavi-manifest.yaml"
    Invoke-WebRequest -UseBasicParsing "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/master/data/manifest.yaml" -OutFile $yaml
    & target\release\marquee-cli.exe knowledge $yaml $knowledge
    if ($LASTEXITCODE -ne 0) { throw "The database of known games couldn't be made." }
}
$out = "dist\Marquee"
if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item target\release\marquee.exe, target\release\marquee-agent.exe, $knowledge, THIRD-PARTY.md $out
New-Item -ItemType Directory -Force "$out\licenses" | Out-Null
Copy-Item assets\fonts\OFL.txt "$out\licenses\Mona Sans.txt"
Copy-Item crates\app\ui\icons\LICENSE "$out\licenses\Phosphor.txt"

$iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
if ($iscc) {
    & $iscc /Qp "/DVersion=$version" installer\marquee.iss
    if ($LASTEXITCODE -ne 0) { throw "The installer couldn't be made." }
} else { Write-Warning "Inno Setup 6 isn't installed, so there's no installer this time." }

# The portable copy keeps its library in a data folder beside the program.
"Marquee keeps its library in the data folder next to this file. Delete this file to use the normal place instead." | Out-File -Encoding ascii "$out\portable.txt"
$zip = "dist\Marquee-$version-portable.zip"
if (Test-Path $zip) { Remove-Item $zip }
# Compress-Archive in Windows PowerShell writes backslashes, which other unzip tools trip over.
& "$env:SystemRoot\System32\tar.exe" -a -c -f $zip -C dist Marquee
if ($LASTEXITCODE -ne 0) { throw "The portable zip couldn't be made." }
Remove-Item "$out\portable.txt"
Get-ChildItem dist -File | ForEach-Object { "{0}  {1:N1} MB" -f $_.Name, ($_.Length / 1MB) }
