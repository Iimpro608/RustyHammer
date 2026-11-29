<#
Installs a release build of Rusty Hammer like an ordinary program.

  <TargetDir>\RustyHammer.exe        stable launcher, the shortcuts point here
  <TargetDir>\current.txt            which versions\<name> the launcher starts
  <TargetDir>\versions\<name>\       rusty-hammer.exe, wfedit-mcp.exe, assets\, scripts\
  <TargetDir>\install.json           what this script created, read by uninstall.ps1

A running copy keeps its own versions\ folder, so installing over it is safe: the new version
starts next time. Old versions are removed when nothing runs from them; the last two are kept.

  powershell -ExecutionPolicy Bypass -File scripts\install.ps1 [-Build] [-BuildDir <cargo target dir>]
      [-TargetDir <dir>] [-DesktopDir <dir>] [-StartMenuDir <dir>] [-NoShortcuts]

Without -BuildDir the exe is taken from $env:CARGO_TARGET_DIR\release, else <source>\target\release.
-DesktopDir / -StartMenuDir point the shortcuts elsewhere (tests use a sandbox folder).
#>
param(
    [string]$Source = (Split-Path -Parent $PSScriptRoot),
    [string]$BuildDir = "",
    [string]$TargetDir = "C:\Users\user\Desktop\gmod-server\tools\map-editor\RustyHammer",
    [string]$DesktopDir = [Environment]::GetFolderPath("Desktop"),
    [string]$StartMenuDir = [Environment]::GetFolderPath("Programs"),
    [switch]$Build,
    [switch]$NoShortcuts
)
$ErrorActionPreference = "Stop"

if (-not $BuildDir) {
    if ($env:CARGO_TARGET_DIR) { $BuildDir = $env:CARGO_TARGET_DIR } else { $BuildDir = Join-Path $Source "target" }
}
if ($Build) {
    $env:CARGO_TARGET_DIR = $BuildDir
    & cargo build --release --manifest-path (Join-Path $Source "Cargo.toml") --bins
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
}
$rel = Join-Path $BuildDir "release"
$exe = Join-Path $rel "rusty-hammer.exe"
$launcher = Join-Path $rel "rusty-hammer-launcher.exe"
foreach ($f in @($exe, $launcher)) {
    if (-not (Test-Path $f)) { throw "no build: $f (run with -Build)" }
}

$version = (Select-String -Path (Join-Path $Source "Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$name = "$version-" + (Get-Date -Format "yyyyMMdd-HHmmss")

$createdRoot = -not (Test-Path $TargetDir)
$manifestPath = Join-Path $TargetDir "install.json"
$manifest = $null
if (Test-Path $manifestPath) { $manifest = Get-Content $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json }
if ($manifest) { $createdRoot = [bool]$manifest.created_root }

# 1. the new version, side by side with whatever is there
$verDir = Join-Path $TargetDir "versions\$name"
New-Item -ItemType Directory -Force $verDir | Out-Null
Copy-Item $exe $verDir
$mcp = Join-Path $rel "wfedit-mcp.exe"
if (Test-Path $mcp) { Copy-Item $mcp $verDir }
New-Item -ItemType Directory -Force (Join-Path $verDir "assets") | Out-Null
foreach ($a in @("icons", "app", "projects")) {
    Copy-Item -Recurse (Join-Path $Source "assets\$a") (Join-Path $verDir "assets\$a")
}
Copy-Item (Join-Path $Source "assets\FiraSans-License.txt") (Join-Path $verDir "assets")
New-Item -ItemType Directory -Force (Join-Path $verDir "scripts") | Out-Null
Get-ChildItem (Join-Path $Source "scripts") -File -Filter *.py | Where-Object { $_.Name -ne "make_app_icon.py" } |
    ForEach-Object { Copy-Item $_.FullName (Join-Path $verDir "scripts") }

# 2. the launcher; it only runs for a moment, but if it is busy right now the old one is just as good
$stable = Join-Path $TargetDir "RustyHammer.exe"
try {
    Copy-Item $launcher $stable -Force
} catch {
    if (-not (Test-Path $stable)) { throw }
    Write-Warning "RustyHammer.exe is in use, kept the previous launcher: $_"
}

# 3. switch: written to a temporary file and renamed, so the launcher never reads half a line
$cur = Join-Path $TargetDir "current.txt"
$tmp = "$cur.tmp"
[IO.File]::WriteAllText($tmp, "versions\$name", (New-Object Text.UTF8Encoding $false))
Move-Item $tmp $cur -Force

# 4. shortcuts
$links = @()
if (-not $NoShortcuts) {
    $shell = New-Object -ComObject WScript.Shell
    foreach ($d in @($DesktopDir, $StartMenuDir)) {
        if (-not $d) { continue }
        New-Item -ItemType Directory -Force $d | Out-Null
        $lnk = Join-Path $d "Rusty Hammer.lnk"
        $s = $shell.CreateShortcut($lnk)
        $s.TargetPath = $stable
        $s.WorkingDirectory = $TargetDir
        $s.IconLocation = "$stable,0"
        $s.Description = "Rusty Hammer - редактор карт для движка Source"
        $s.Save()
        $links += $lnk
    }
}
if ($manifest -and $manifest.shortcuts) {
    foreach ($l in $manifest.shortcuts) { if ($links -notcontains $l -and (Test-Path $l)) { $links += $l } }
}

# 5. old versions: keep the current and the two before it; a folder in use cannot be deleted and stays
$keep = 3
Get-ChildItem (Join-Path $TargetDir "versions") -Directory -Filter *.old | ForEach-Object { Remove-Item -Recurse -Force $_.FullName -ErrorAction SilentlyContinue }
$all = Get-ChildItem (Join-Path $TargetDir "versions") -Directory | Where-Object { $_.Name -ne $name -and $_.Name -notlike "*.old" } | Sort-Object CreationTime -Descending
foreach ($v in ($all | Select-Object -Skip ($keep - 1))) {
    # renaming fails while a copy runs from the folder; deleting in place would strip its assets and keep only the locked exe
    $gone = Join-Path $v.Parent.FullName "$($v.Name).old"
    try { Rename-Item $v.FullName $gone -ErrorAction Stop } catch { Write-Host "kept $($v.Name): in use"; continue }
    Remove-Item -Recurse -Force $gone -ErrorAction SilentlyContinue
}

$m = [ordered]@{ created_root = $createdRoot; target = $TargetDir; current = "versions\$name"; shortcuts = $links; installed = (Get-Date -Format s) }
[IO.File]::WriteAllText($manifestPath, ($m | ConvertTo-Json), (New-Object Text.UTF8Encoding $false))
Copy-Item (Join-Path $PSScriptRoot "uninstall.ps1") (Join-Path $TargetDir "uninstall.ps1") -Force

Write-Host "Rusty Hammer $version installed: $verDir"
foreach ($l in $links) { Write-Host "shortcut: $l" }
