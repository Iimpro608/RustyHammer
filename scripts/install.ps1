<#
Installs a release build of Rusty Hammer like an ordinary program.

  <TargetDir>\RustyHammer.exe        stable launcher, the shortcuts point here
  <TargetDir>\current.txt            which versions\<name> the launcher starts
  <TargetDir>\versions\<name>\       rusty-hammer.exe, wfedit-mcp.exe, assets\, scripts\
  <TargetDir>\install.json           what this script created, read by uninstall.ps1

A running copy keeps its own versions\ folder, so installing over it is safe: the new version
starts next time. Old versions are removed when nothing runs from them; the last two are kept.

  powershell -ExecutionPolicy Bypass -File scripts\install.ps1 -FromDev <builds\dev\<build>>
      [-TargetDir <dir>] [-DesktopDir <dir>] [-StartMenuDir <dir>] [-NoShortcuts]
  powershell -ExecutionPolicy Bypass -File scripts\install.ps1 [-Build] [-BuildDir <cargo target dir>] ...

-FromDev installs a published dev build as it is (the exe that passed the checks, its assets and scripts).
Otherwise the exe is taken from -BuildDir\release ($env:CARGO_TARGET_DIR, else <source>\target); -Build
builds it first with the identifier publish_dev.ps1 would give it.
The version folder is named <version>-<build>, both read from the exe itself (`--build-id`), so the
installed copy, install.json and the program's «О программе» name the same build. A plain cargo build
(dev-<hash>) is refused unless -AllowDev.
-DesktopDir / -StartMenuDir point the shortcuts elsewhere (tests use a sandbox folder); an empty one makes none there.
-Licensed installs a build with access keys (with -Build it is built so, the three values read from
-LicenseConfig, see license_build.ps1); without it a build that asks for a key is refused. Off by default.
#>
param(
    [string]$Source = (Split-Path -Parent $PSScriptRoot),
    [string]$FromDev = "",
    [string]$BuildDir = "",
    [string]$TargetDir = (Join-Path $env:LOCALAPPDATA "Programs\RustyHammer"),
    [string]$DesktopDir = [Environment]::GetFolderPath("Desktop"),
    [string]$StartMenuDir = [Environment]::GetFolderPath("Programs"),
    [switch]$Build,
    [switch]$AllowDev,
    [switch]$NoShortcuts,
    [switch]$Licensed,
    [string]$LicenseConfig = (Join-Path $env:LOCALAPPDATA "RustyHammer\license_build.json")
)
$ErrorActionPreference = "Stop"
. (Join-Path $PSScriptRoot "license_build.ps1")
# the exe answers --version in UTF-8
try { [Console]::OutputEncoding = New-Object Text.UTF8Encoding $false } catch {}

if (-not $BuildDir) {
    if ($env:CARGO_TARGET_DIR) { $BuildDir = $env:CARGO_TARGET_DIR } else { $BuildDir = Join-Path $Source "target" }
}
$rel = Join-Path $BuildDir "release"
if ($FromDev) {
    if ($Build) { throw "-FromDev installs a build that is already made; -Build does not go with it" }
    $exe = Join-Path $FromDev "rusty-hammer.exe"
    # older dev folders have no launcher of their own; it only reads current.txt, any recent one does
    $launcher = Join-Path $FromDev "rusty-hammer-launcher.exe"
    if (-not (Test-Path $launcher)) { $launcher = Join-Path $rel "rusty-hammer-launcher.exe" }
    $mcp = Join-Path $FromDev "wfedit-mcp.exe"
} else {
    if ($Build) {
        $dirty = git -C $Source status --porcelain --untracked-files=no
        if ($dirty -and -not $AllowDev) { throw "uncommitted changes in $Source; commit them, or -AllowDev for a developer build" }
        $was = $env:WF_BUILD_ID
        if (-not $dirty) { $env:WF_BUILD_ID = (Get-Date -Format "yyyyMMdd-HHmmss") + "-" + (git -C $Source rev-parse --short=7 HEAD).Trim() }
        $env:CARGO_TARGET_DIR = $BuildDir
        $restore = if ($Licensed) { Use-LicenseBuild $LicenseConfig } else { $null }
        try {
            $features = if ($Licensed) { @("--features", "licensed") } else { @() }
            & cargo build --release --manifest-path (Join-Path $Source "Cargo.toml") --bins @features
            if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
        } finally {
            $env:WF_BUILD_ID = $was
            if ($restore) { & $restore }
        }
    }
    $exe = Join-Path $rel "rusty-hammer.exe"
    $launcher = Join-Path $rel "rusty-hammer-launcher.exe"
    $mcp = Join-Path $rel "wfedit-mcp.exe"
}
foreach ($f in @($exe, $launcher)) {
    if (-not (Test-Path $f)) { throw "no build: $f" }
}

# the exe has no console; its answer comes through the redirected stdout
$buildId = (& $exe --build-id | Out-String).Trim()
$line = (& $exe --version | Out-String).Trim()
Test-LicenseLine $line $Licensed.IsPresent
if ($buildId -notmatch '^\d{8}-\d{6}-[0-9a-f]{7,}$') {
    if (-not $AllowDev) { throw "$exe is a developer build ('$buildId'), not a published one; install a builds\dev folder with -FromDev, or pass -AllowDev" }
    if ($buildId -notmatch '^dev-[0-9a-z-]+$') { throw "$exe did not name its build (answered '$buildId')" }
}
if ($FromDev -and (Split-Path -Leaf $FromDev) -ne $buildId) { throw "$FromDev holds build ${buildId}; the folder and the exe disagree" }
$version = ($line -split ' ')[2].TrimEnd(',')
if ($version -notmatch '^\d+\.\d+\.\d+') { throw "cannot read the version from '$line'" }
$name = "$version-$buildId"

$createdRoot = -not (Test-Path $TargetDir)
$manifestPath = Join-Path $TargetDir "install.json"
$manifest = $null
if (Test-Path $manifestPath) { $manifest = Get-Content $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json }
if ($manifest) { $createdRoot = [bool]$manifest.created_root }

# 1. the new version, side by side with whatever is there; the same build installed again is already there
$verDir = Join-Path $TargetDir "versions\$name"
if (Test-Path (Join-Path $verDir "rusty-hammer.exe")) {
    Write-Host "build $buildId is already in $verDir; switching to it"
} else {
    $part = "$verDir.part"
    if (Test-Path $part) { Remove-Item -Recurse -Force $part }
    New-Item -ItemType Directory -Force $part | Out-Null
    Copy-Item $exe $part
    if (Test-Path $mcp) { Copy-Item $mcp $part }
    if ($FromDev) {
        Copy-Item -Recurse (Join-Path $FromDev "assets") (Join-Path $part "assets")
        Copy-Item -Recurse (Join-Path $FromDev "scripts") (Join-Path $part "scripts")
    } else {
        New-Item -ItemType Directory -Force (Join-Path $part "assets") | Out-Null
        foreach ($a in @("icons", "app", "heads", "fonts", "lang", "lessons", "mouse", "brand")) {
            Copy-Item -Recurse (Join-Path $Source "assets\$a") (Join-Path $part "assets\$a")
        }
        Copy-Item (Join-Path $Source "assets\FiraSans-License.txt") (Join-Path $part "assets")
        New-Item -ItemType Directory -Force (Join-Path $part "scripts") | Out-Null
        Get-ChildItem (Join-Path $Source "scripts") -File -Filter *.py | Where-Object { $_.Name -ne "make_app_icon.py" } |
            ForEach-Object { Copy-Item $_.FullName (Join-Path $part "scripts") }
    }
    [IO.File]::WriteAllText((Join-Path $part "version.txt"), "$line`r`n", (New-Object Text.UTF8Encoding $false))
    Rename-Item $part (Split-Path -Leaf $verDir)
}

# the folder name does not say whether the build asks for a key: the exe about to be started is asked itself
Test-LicenseLine ((& (Join-Path $verDir "rusty-hammer.exe") --version | Out-String).Trim()) $Licensed.IsPresent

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
        $s.Description = "Rusty Hammer $version, сборка $buildId - редактор карт для движка Source"
        $s.Save()
        $links += $lnk
    }
}
if ($manifest -and $manifest.shortcuts) {
    # a listed shortcut may since have been pointed at something else; uninstall must not take that one away
    $shell = New-Object -ComObject WScript.Shell
    foreach ($l in $manifest.shortcuts) {
        if ($links -contains $l -or -not (Test-Path $l)) { continue }
        if ($shell.CreateShortcut($l).TargetPath -eq $stable) { $links += $l } else { Write-Host "no longer ours, left out of install.json: $l" }
    }
}

# 5. old versions: keep the current and the two before it; a folder in use cannot be deleted and stays
$keep = 3
Get-ChildItem (Join-Path $TargetDir "versions") -Directory -Filter *.old | ForEach-Object { Remove-Item -Recurse -Force $_.FullName -ErrorAction SilentlyContinue }
$all = Get-ChildItem (Join-Path $TargetDir "versions") -Directory | Where-Object { $_.Name -ne $name -and $_.Name -notlike "*.old" -and $_.Name -notlike "*.part" } | Sort-Object CreationTime -Descending
foreach ($v in ($all | Select-Object -Skip ($keep - 1))) {
    # renaming fails while a copy runs from the folder; deleting in place would strip its assets and keep only the locked exe
    $gone = Join-Path $v.Parent.FullName "$($v.Name).old"
    try { Rename-Item $v.FullName $gone -ErrorAction Stop } catch { Write-Host "kept $($v.Name): in use"; continue }
    Remove-Item -Recurse -Force $gone -ErrorAction SilentlyContinue
}

$m = [ordered]@{ created_root = $createdRoot; target = $TargetDir; current = "versions\$name"; version = $version; build = $buildId; line = $line; shortcuts = $links; installed = (Get-Date -Format s) }
[IO.File]::WriteAllText($manifestPath, ($m | ConvertTo-Json), (New-Object Text.UTF8Encoding $false))
Copy-Item (Join-Path $PSScriptRoot "uninstall.ps1") (Join-Path $TargetDir "uninstall.ps1") -Force

Write-Host "$line installed: $verDir"
foreach ($l in $links) { Write-Host "shortcut: $l" }
