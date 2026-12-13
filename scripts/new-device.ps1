param(
    [Parameter(Mandatory = $true)]
    [ValidatePattern("^[a-z0-9._-]{3,48}$")]
    [string]$DeviceId,

    [Parameter(Mandatory = $true)]
    [string]$DisplayName,

    [ValidateSet("usb", "receiver", "bluetooth_classic", "bluetooth_le")]
    [string]$Transport = "bluetooth_le",

    [switch]$WithAdapter
)

$ErrorActionPreference = "Stop"

$profilePath = Join-Path "profiles\builtin" ("{0}.json" -f $DeviceId.Replace(".", "_"))
$researchDir = Join-Path "research\devices" $DeviceId.Replace(".", "-")
$researchReadme = Join-Path $researchDir "README.md"

if (Test-Path $profilePath) {
    throw "Refusing to overwrite existing profile: $profilePath"
}
if (Test-Path $researchReadme) {
    throw "Refusing to overwrite existing research log: $researchReadme"
}

$iface = if ($Transport -eq "bluetooth_le") { "gatt" } else { "hid" }
$adapterId = if ($Transport -eq "bluetooth_le") { "standard.ble_keyboard" } elseif ($Transport -eq "bluetooth_classic") { "standard.bt_classic_keyboard" } else { "readonly.generic" }
$stdReads = if ($Transport -eq "bluetooth_le") { @("ble_battery_bas", "ble_device_info_dis") } else { @("hid_metadata") }

$profileObj = [ordered]@{
    schema_version = "1.0.0"
    profile_id = $DeviceId
    version = "1.0.0"
    display_name = $DisplayName
    category = "keyboard"
    adapter_id = $adapterId
    transport = $Transport
    required_interfaces = @($iface)
    match_rules = [ordered]@{
        vid = $null
        pid = $null
        required_hid_usage_page = $null
        required_hid_usage = $null
        required_hid_feature_len = $null
        required_gatt_services = @()
        optional_gatt_services = @()
        name_hints = @($DisplayName)
        require_keyboard_category = $true
    }
    exclusions = @()
    layout_ref = $null
    standard_reads = $stdReads
    limits = [ordered]@{
        allow_vendor_writes = $false
        max_payload_bytes = 0
    }
    evidence_refs = @($researchReadme.Replace("\", "/"))
    ui_hints = [ordered]@{
        summary = "Scaffolded read-only profile for $DisplayName ($Transport). No unverified vendor writes enabled."
        badge_label = "Read-Only Draft"
    }
}

$profileDir = Split-Path $profilePath -Parent
if (-not (Test-Path $profileDir)) { New-Item -ItemType Directory -Path $profileDir -Force | Out-Null }
$profileObj | ConvertTo-Json -Depth 6 | Set-Content -Path $profilePath -Encoding UTF8

New-Item -ItemType Directory -Path $researchDir -Force | Out-Null
@"
# $DisplayName — Device Integration Research Log

> **Status**: Draft (Read-Only Standard Inspection Only)
> **Policy**: Separate verified observations from hypotheses. Never embed personal MAC addresses, serial numbers, or OS instance paths.

## 1. Observed Identity ($Transport)
- Model: $DisplayName
- Profile ID: ``$DeviceId``
- Standard capabilities verified: Pending sanitized diagnostic capture.

## 2. Recorded Negative / Positive Experiments
| Date | Operation | Observed Result | Classification |
|---|---|---|---|
| TBD | Passive discovery & standard read | Pending | Pending |
"@ | Set-Content -Path $researchReadme -Encoding UTF8

Write-Host "Created profile: $profilePath"
Write-Host "Created research log: $researchReadme"

if ($WithAdapter) {
    $adapterDir = "templates\adapter\generated"
    $adapterPath = Join-Path $adapterDir ("{0}_adapter.rs" -f $DeviceId.Replace(".", "_").Replace("-", "_"))
    if (Test-Path $adapterPath) {
        throw "Refusing to overwrite existing adapter scaffold: $adapterPath"
    }
    if (-not (Test-Path $adapterDir)) { New-Item -ItemType Directory -Path $adapterDir -Force | Out-Null }
    Copy-Item "templates\adapter\minimal_keyboard_adapter.rs" $adapterPath
    Write-Host "Created minimal read-only adapter scaffold: $adapterPath"
}
