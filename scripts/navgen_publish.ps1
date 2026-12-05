# The NavGen folder that ships beside RustyHammer.exe: a self-contained build (no .NET to install), made from a copy
# of NavGen's sources. The source folder is only read; the build happens in a work copy.
#
#   powershell -File navgen_publish.ps1 -Source <folder with NavGen.csproj> -Out <release>\NavGen
#
# The editor looks for NavGen\NavGen.exe next to itself when no path is set in the settings.
param(
    [Parameter(Mandatory = $true)][string]$Source,
    [Parameter(Mandatory = $true)][string]$Out,
    [string]$Work = (Join-Path ([IO.Path]::GetTempPath()) "rh_navgen_publish_$PID")
)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path -LiteralPath (Join-Path $Source 'NavGen.csproj'))) { throw "no NavGen.csproj in $Source" }
if (Test-Path -LiteralPath $Work) { Remove-Item -LiteralPath $Work -Recurse -Force }
New-Item -ItemType Directory -Path $Work | Out-Null
# sources only: a bin/obj left in the source folder would be taken as this build's
Get-ChildItem -LiteralPath $Source -File | Where-Object { $_.Extension -in '.cs', '.csproj' } | Copy-Item -Destination $Work
$env:DOTNET_CLI_TELEMETRY_OPTOUT = '1'
$env:DOTNET_SKIP_FIRST_TIME_EXPERIENCE = '1'
$env:DOTNET_CLI_HOME = Join-Path $Work '.dotnet'
try {
    $pub = Join-Path $Work 'publish'
    # no trimming: it can drop what reflection-based JSON and LINQ need, and the saving is small
    dotnet publish (Join-Path $Work 'NavGen.csproj') -c Release -r win-x64 --self-contained true -p:PublishTrimmed=false -p:DebugType=none -o $pub --disable-build-servers -p:UseSharedCompilation=false
    if ($LASTEXITCODE -ne 0) { throw "dotnet publish failed ($LASTEXITCODE)" }
    if (-not (Test-Path -LiteralPath (Join-Path $pub 'NavGen.exe'))) { throw 'no NavGen.exe in the publish output' }
    if (Test-Path -LiteralPath $Out) { Remove-Item -LiteralPath $Out -Recurse -Force }
    New-Item -ItemType Directory -Path $Out -Force | Out-Null
    Copy-Item -Path (Join-Path $pub '*') -Destination $Out -Recurse
    $mb = (Get-ChildItem -LiteralPath $Out -Recurse -File | Measure-Object Length -Sum).Sum / 1MB
    "NavGen -> $Out, {0:N1} MB" -f $mb
} finally {
    Remove-Item -LiteralPath $Work -Recurse -Force -ErrorAction SilentlyContinue
}
