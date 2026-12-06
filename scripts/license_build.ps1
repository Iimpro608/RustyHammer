<#
For publish_dev.ps1 and install.ps1 -Licensed: the three values a build with access keys is made with, from a
file kept outside git (the key server's `rh-license pubkey` prints them):

  {
    "RH_LICENSE_PUBKEY": "<64 hex>",
    "RH_LICENSE_FP": "<64 hex>",
    "RH_LICENSE_SERVER": "keys.example.org:41415"
  }

Dot-source it, then: $restore = Use-LicenseBuild $ConfigPath ... & $restore
#>

$LicenseMark = ', с ключами доступа'

function Use-LicenseBuild([string]$Config) {
    if (-not (Test-Path $Config)) { throw "-Licensed: no settings file $Config (the three values from 'rh-license pubkey')" }
    $c = Get-Content $Config -Raw -Encoding UTF8 | ConvertFrom-Json
    foreach ($k in 'RH_LICENSE_PUBKEY', 'RH_LICENSE_FP') {
        if ("$($c.$k)" -notmatch '^[0-9a-fA-F]{64}$') { throw "-Licensed: $k in $Config is not 64 hex signs" }
    }
    if (-not "$($c.RH_LICENSE_SERVER)".Trim()) { throw "-Licensed: RH_LICENSE_SERVER in $Config is empty" }
    $old = @{}
    foreach ($k in 'RH_LICENSE_PUBKEY', 'RH_LICENSE_FP', 'RH_LICENSE_SERVER') {
        $old[$k] = [Environment]::GetEnvironmentVariable($k)
        [Environment]::SetEnvironmentVariable($k, "$($c.$k)".Trim())
    }
    { foreach ($k in $old.Keys) { [Environment]::SetEnvironmentVariable($k, $old[$k]) } }.GetNewClosure()
}

# The exe's own line says whether it asks for a key; a build made one way is never published as the other.
function Test-LicenseLine([string]$Line, [bool]$Licensed) {
    $has = $Line.Contains($LicenseMark)
    if ($Licensed -and -not $has) { throw "-Licensed, but the exe does not ask for a key: '$Line'" }
    if (-not $Licensed -and $has) { throw "the exe asks for an access key; pass -Licensed to publish it as such: '$Line'" }
}
