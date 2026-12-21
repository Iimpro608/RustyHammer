# Runs one of the scripts here in Blender without a window, with MPFB from a profile folder of its own
# (the Blender settings of the machine stay untouched).
#   & scripts/heads/run.ps1 -Profile <folder with MPFB installed> -Script build_heads.py -ScriptArgs @(<out dir>)
param(
    [Parameter(Mandatory)][string]$Script,
    [Parameter(Mandatory)][string]$Profile,
    [string]$Blender = "C:/Program Files (x86)/Steam/steamapps/common/Blender/blender.exe",
    [string[]]$ScriptArgs = @()
)
$env:BLENDER_USER_RESOURCES = $Profile
$env:BLENDER_USER_CONFIG = "$Profile/config"
$env:BLENDER_USER_SCRIPTS = "$Profile/scripts"
$env:BLENDER_USER_EXTENSIONS = "$Profile/extensions"
$env:BLENDER_USER_DATAFILES = "$Profile/datafiles"
$a = @("--background", "--python-exit-code", "1", "--python", (Join-Path $PSScriptRoot $Script), "--") + $ScriptArgs
& $Blender @a 2>&1 | Where-Object { $_ -notmatch '^\[(DEBUG|INFO )' }
"EXIT $LASTEXITCODE"
