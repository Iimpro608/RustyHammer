<#
Publishes a dev build: builds/dev/<yyyymmdd-hhmmss>-<short hash>, current.txt moves to it, prev.txt keeps
the one before.

The folder name and the identifier inside the exe are one string: the exe is built with WF_BUILD_ID set to
the folder name (build.rs refuses an identifier that does not name HEAD of a clean tree), and before anything
is copied the built exe is asked for its identifier (`rusty-hammer.exe --build-id`) and must answer the same.

  powershell -ExecutionPolicy Bypass -File scripts\publish_dev.ps1 [-TargetDir <cargo target dir>]
      [-DevDir <dir>] [-NoBuild]

-NoBuild takes the exe already in <TargetDir>\release; the folder is then named by what that exe says,
and it must still name HEAD of this tree.

-Licensed builds with access keys (cargo feature `licensed`), the server's three values read from
-LicenseConfig (outside git, see license_build.ps1). Off by default; a build is published only as what its
own version line says it is.
#>
param(
    [string]$Source = (Split-Path -Parent $PSScriptRoot),
    [string]$TargetDir = $env:CARGO_TARGET_DIR,
    [string]$DevDir = (Join-Path $Source "target\dev-builds"),
    [switch]$NoBuild,
    [switch]$Licensed,
    [string]$LicenseConfig = (Join-Path $env:LOCALAPPDATA "RustyHammer\license_build.json")
)
$ErrorActionPreference = "Stop"
. (Join-Path $PSScriptRoot "license_build.ps1")
# the exe answers --version in UTF-8
try { [Console]::OutputEncoding = New-Object Text.UTF8Encoding $false } catch {}
if (-not $TargetDir) { $TargetDir = Join-Path $Source "target" }

$dirty = @(git -C $Source status --porcelain --untracked-files=no)
if ($LASTEXITCODE -ne 0) { throw "git status failed in $Source" }
# a new file in assets\ or scripts\ would be copied into the build under a clean commit's name; ignored ones are not listed
$dirty += @(git -C $Source status --porcelain --untracked-files=all -- assets scripts | Where-Object { $_ -like '`?`? *' })
if ($LASTEXITCODE -ne 0) { throw "git status failed in $Source" }
$dirty = @($dirty | Where-Object { $_ })
if ($dirty) { throw "uncommitted changes in $Source; a published build is made from a commit:`n$($dirty -join "`n")" }
$sha = (git -C $Source rev-parse --short=7 HEAD).Trim()

$rel = Join-Path $TargetDir "release"
$exe = Join-Path $rel "rusty-hammer.exe"
if ($NoBuild) {
    $name = $null
} else {
    $name = (Get-Date -Format "yyyyMMdd-HHmmss") + "-$sha"
    $was = $env:WF_BUILD_ID
    $env:WF_BUILD_ID = $name
    $env:CARGO_TARGET_DIR = $TargetDir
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
if (-not (Test-Path $exe)) { throw "no build: $exe" }

# the exe has no console; its answer comes through the redirected stdout
$id = (& $exe --build-id | Out-String).Trim()
if ($id -notmatch '^\d{8}-\d{6}-([0-9a-f]{7,})$') { throw "$exe is not a published build: it says '$id' (built without WF_BUILD_ID?)" }
if (-not ($sha.StartsWith($Matches[1]) -or $Matches[1].StartsWith($sha))) { throw "$exe was built from $($Matches[1]), this tree is at $sha" }
if ($name -and $id -ne $name) { throw "$exe says $id, the folder would be $name" }
$name = $id
$line = (& $exe --version | Out-String).Trim()
Test-LicenseLine $line $Licensed.IsPresent

$D = $DevDir
if (Test-Path "$D/$name") { throw "already published: $D/$name" }
$tmp = "$D/.$name.tmp"
New-Item -ItemType Directory -Force "$tmp/assets", "$tmp/scripts" | Out-Null
Copy-Item $exe "$tmp/"
# the launcher too, so install.ps1 -FromDev installs this folder as it is
foreach ($b in @("wfedit-mcp.exe", "rusty-hammer-launcher.exe")) {
    $f = Join-Path $rel $b
    if (Test-Path $f) { Copy-Item $f "$tmp/" }
}
Get-ChildItem "$Source/assets" -Directory | Where-Object { $_.Name -ne '_variants' } | ForEach-Object { Copy-Item $_.FullName "$tmp/assets/" -Recurse }
Get-ChildItem "$Source/assets" -File | Copy-Item -Destination "$tmp/assets/"
Get-ChildItem "$Source/scripts" -File -Filter *.py | Copy-Item -Destination "$tmp/scripts/"
$enc = New-Object Text.UTF8Encoding $false
[IO.File]::WriteAllText("$tmp/version.txt", "$line`r`n", $enc)
Rename-Item $tmp $name
$prev = if (Test-Path "$D/current.txt") { (Get-Content "$D/current.txt" -Raw).Trim() } else { '' }
if ($prev) { [IO.File]::WriteAllText("$D/prev.txt.new", $prev, $enc); Move-Item "$D/prev.txt.new" "$D/prev.txt" -Force }
[IO.File]::WriteAllText("$D/current.txt.new", $name, $enc); Move-Item "$D/current.txt.new" "$D/current.txt" -Force
"published $name (prev $prev): $line"
