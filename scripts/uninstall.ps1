<#
Removes what install.ps1 created: the shortcuts it made, the launcher, versions\, current.txt,
install.json and this script; the install folder itself only when install.ps1 created it.
Settings and recent maps in %LOCALAPPDATA%\RustyHammer are the user's data and stay.

  powershell -ExecutionPolicy Bypass -File <install dir>\uninstall.ps1 [-TargetDir <dir>]
#>
param(
    [string]$TargetDir = $PSScriptRoot
)
$ErrorActionPreference = "Stop"
$manifestPath = Join-Path $TargetDir "install.json"
if (-not (Test-Path $manifestPath)) { throw "not an install folder (no install.json): $TargetDir" }
$m = Get-Content $manifestPath -Raw -Encoding UTF8 | ConvertFrom-Json

foreach ($l in $m.shortcuts) {
    if ($l -and (Test-Path $l)) { Remove-Item -Force $l; Write-Host "removed $l" }
}
$failed = @()
foreach ($p in @("versions", "RustyHammer.exe", "current.txt", "current.txt.tmp")) {
    $f = Join-Path $TargetDir $p
    if (Test-Path $f) {
        try { Remove-Item -Recurse -Force $f -ErrorAction Stop } catch { $failed += $f }
    }
}
if ($failed.Count -gt 0) {
    Write-Warning "Rusty Hammer is still running, could not remove: $($failed -join ', '). Close it and run uninstall again."
    exit 1
}
Remove-Item -Force $manifestPath
$self = Join-Path $TargetDir "uninstall.ps1"
if (Test-Path $self) { Remove-Item -Force $self }
if ($m.created_root -and -not (Get-ChildItem -Force $TargetDir | Select-Object -First 1)) {
    Remove-Item -Force $TargetDir
}
Write-Host "Rusty Hammer removed from $TargetDir"
