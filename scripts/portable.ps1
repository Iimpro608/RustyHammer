# Package a standard build from publish_dev.ps1 without copying installer state or personal settings.
param(
    [Parameter(Mandatory)][string]$FromDev,
    [Parameter(Mandatory)][string]$Destination
)
$ErrorActionPreference = 'Stop'
$source = Split-Path -Parent $PSScriptRoot
$Destination = [IO.Path]::GetFullPath($Destination)
if (Test-Path -LiteralPath $Destination) { throw "Already exists: $Destination" }
$work = Join-Path (Split-Path -Parent $Destination) ("rh-package-" + [guid]::NewGuid())
$installed = Join-Path $work "installed"
$root = Join-Path $work "RustyHammer"
New-Item -ItemType Directory -Path $root -Force | Out-Null
& "$PSScriptRoot/install.ps1" -FromDev $FromDev -TargetDir $installed -NoShortcuts
$relative = (Get-Content -LiteralPath "$installed/current.txt" -Raw).Trim()
if ($relative -notmatch '^versions\\[\d.]+-\d{8}-\d{6}-[0-9a-f]{7,}$') { throw "Unexpected install path" }
$bin = Join-Path $root $relative
New-Item -ItemType Directory -Path "$bin/scripts", "$root/docs" -Force | Out-Null
foreach ($name in @("RustyHammer.exe","current.txt")) {
    Copy-Item -LiteralPath "$installed/$name" -Destination $root
}
foreach ($name in @("rusty-hammer.exe","wfedit-mcp.exe","version.txt","assets")) {
    Copy-Item -LiteralPath "$installed/$relative/$name" -Destination $bin -Recurse
}
foreach ($name in @("wf_export.py","lod_make.py","wfctl.py")) {
    Copy-Item -LiteralPath "$installed/$relative/scripts/$name" -Destination "$bin/scripts"
}
Copy-Item -LiteralPath "$source/scripts/blender" -Destination "$bin/scripts" -Recurse
foreach ($name in @("LICENSE-MIT","LICENSE-APACHE")) {
    Copy-Item -LiteralPath "$source/$name" -Destination $root
}
Copy-Item -LiteralPath "$source/docs/ASSISTANT_MCP.md" -Destination "$root/docs"
Copy-Item -LiteralPath "$source/docs/START.txt" -Destination $root
$unexpected = Get-ChildItem -LiteralPath $root -File -Recurse -Force | Where-Object {
    $_.Name -match '^(assist|settings|prefs|install|license_build)\.json$|\.pyc$|\.(key|pem|pfx|vmf|bsp|log)$|^keys_for_owner\.txt$'
}
if ($unexpected) { throw "Unexpected file in package: $($unexpected[0].Name)" }
Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::CreateFromDirectory($root,$Destination,[IO.Compression.CompressionLevel]::Optimal,$true)
Get-FileHash -LiteralPath $Destination -Algorithm SHA256
Write-Host "Temporary staging directory: $work"
