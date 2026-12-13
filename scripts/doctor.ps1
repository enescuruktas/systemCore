# SystemCore Windows Gelistirici Ortami Kontrol Betigi (Salt Okunur)
# Sistemde hicbir degisiklik yapmaz, paket/surucu kurmaz ve kisisel yollari maskeler.

$ErrorActionPreference = "SilentlyContinue"

function Redact-Path([string]$text) {
    if (-not $text) { return "" }
    $userProfile = $env:USERPROFILE
    if ($userProfile) {
        $text = $text.Replace($userProfile, "%USERPROFILE%")
    }
    return $text
}

function Write-Check([string]$status, [string]$name, [string]$detail, [string]$action) {
    Write-Host ("[{0}] {1}: {2}" -f $status, $name, (Redact-Path $detail))
    if ($action -and $status -ne "HAZIR") {
        Write-Host ("    -> Cozum: {0}" -f $action)
    }
}

Write-Host "=== SystemCore Windows Ortam Kontrolu (Salt Okunur) ==="
Write-Host ""

$missingRequired = 0

# 1. Workspace dosyalari ve kilit dosyalari
$reqFiles = @("Cargo.toml", "Cargo.lock", "apps\aula-desktop\package.json", "apps\aula-desktop\package-lock.json", "apps\aula-desktop\src-tauri\Cargo.toml", "apps\aula-desktop\src-tauri\Cargo.lock")
$missingFiles = @()
foreach ($f in $reqFiles) {
    if (-not (Test-Path $f)) { $missingFiles += $f }
}
if ($missingFiles.Count -eq 0) {
    Write-Check "HAZIR" "Depo ve kilit dosyalari" "3 kilit dosyasi ve manifestler mevcut" ""
} else {
    $missingRequired++
    Write-Check "EKSIK - ZORUNLU" "Depo dosyalari" ("Eksik: " + ($missingFiles -join ", ")) "Depo kok dizininden calistirin ve tam klon aldiginizdan emin olun."
}

# 2. Rust & Cargo (>= 1.92 stable MSVC)
$rustcCmd = Get-Command rustc
if ($rustcCmd) {
    $rustcVer = (& rustc --version) 2>$null
    $verMatch = [regex]::Match($rustcVer, "(\d+)\.(\d+)\.(\d+)")
    if ($verMatch.Success) {
        $major = [int]$verMatch.Groups[1].Value
        $minor = [int]$verMatch.Groups[2].Value
        if ($major -gt 1 -or ($major -eq 1 -and $minor -ge 92)) {
            Write-Check "HAZIR" "Rust derleyicisi" $rustcVer ""
        } else {
            $missingRequired++
            Write-Check "EKSIK - ZORUNLU" "Rust surumu" "$rustcVer (en az 1.92 gerekli)" "rustup update stable"
        }
    } else {
        Write-Check "HAZIR" "Rust derleyicisi" $rustcVer ""
    }
} else {
    $missingRequired++
    Write-Check "EKSIK - ZORUNLU" "Rust / Cargo" "Bulunamadi" "https://rustup.rs adresinden Rustup (MSVC) kurun."
}

# 3. Rust MSVC hedefi, rustfmt ve clippy
$rustupCmd = Get-Command rustup
if ($rustupCmd) {
    $targets = (& rustup target list --installed) 2>$null
    if ($targets -match "x86_64-pc-windows-msvc") {
        Write-Check "HAZIR" "Rust hedefi" "x86_64-pc-windows-msvc kurulu" ""
    } else {
        $missingRequired++
        Write-Check "EKSIK - ZORUNLU" "Rust hedefi" "x86_64-pc-windows-msvc eksik" "rustup target add x86_64-pc-windows-msvc"
    }
    $comps = (& rustup component list --installed) 2>$null
    if (($comps -match "rustfmt") -and ($comps -match "clippy")) {
        Write-Check "HAZIR" "Rust bileşenleri" "rustfmt ve clippy kurulu" ""
    } else {
        $missingRequired++
        Write-Check "EKSIK - ZORUNLU" "Rust bilesenleri" "rustfmt veya clippy eksik" "rustup component add rustfmt clippy"
    }
}

# 4. Visual Studio C++ Build Tools & Windows SDK
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$clFound = (Get-Command cl.exe) -ne $null
if ($clFound -or (Test-Path $vswhere)) {
    Write-Check "HAZIR" "MSVC C++ Build Tools" "Kurulum tespit edildi" ""
} else {
    $missingRequired++
    Write-Check "EKSIK - ZORUNLU" "MSVC C++ Build Tools" "Bulunamadi" "Visual Studio Build Tools 2022 icinde 'Desktop development with C++' ve Windows 11 SDK kurun."
}

# 5. Node.js (>= 22, onerilen 24 LTS) & npm
$nodeCmd = Get-Command node
if ($nodeCmd) {
    $nodeVer = (& node --version) 2>$null
    $m = [regex]::Match($nodeVer, "v(\d+)\.")
    if ($m.Success -and [int]$m.Groups[1].Value -ge 22) {
        Write-Check "HAZIR" "Node.js" $nodeVer ""
    } else {
        $missingRequired++
        Write-Check "EKSIK - ZORUNLU" "Node.js" "$nodeVer (Node 24 LTS onerilir, en az v22)" "https://nodejs.org adresinden Node 24 LTS kurun."
    }
} else {
    $missingRequired++
    Write-Check "EKSIK - ZORUNLU" "Node.js" "Bulunamadi" "https://nodejs.org adresinden Node 24 LTS kurun."
}

# 6. WebView2 Runtime
$wv2Reg1 = "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
$wv2Reg2 = "HKCU:\Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
if ((Test-Path $wv2Reg1) -or (Test-Path $wv2Reg2)) {
    Write-Check "HAZIR" "WebView2 Runtime" "Evergreen WebView2 tespit edildi" ""
} else {
    $missingRequired++
    Write-Check "EKSIK - ZORUNLU" "WebView2 Runtime" "Bulunamadi" "Microsoft Edge WebView2 Evergreen Runtime kurun."
}

# 7. Git
if (Get-Command git) {
    $gitVer = (& git --version) 2>$null
    Write-Check "HAZIR" "Git" $gitVer ""
} else {
    Write-Check "ISTEGE BAGLI" "Git" "Bulunamadi" "https://git-scm.com/download/win"
}

# 8. Gelistirme portu (1420)
$port1420 = Get-NetTCPConnection -LocalPort 1420 -State Listen 2>$null
if (-not $port1420) {
    Write-Check "HAZIR" "Vite gelistirme portu (1420)" "Bos / kullanima hazir" ""
} else {
    Write-Check "ISTEGE BAGLI" "Vite gelistirme portu (1420)" "Baska bir surec 1420 portunu kullaniyor" "tauri dev oncesi portu kullanan sureci kapatin."
}

# 9. Istege bagli arastirma araclari
if (Get-Command tshark) {
    Write-Check "ISTEGE BAGLI" "Wireshark / TShark" "Kurulu" ""
} else {
    Write-Check "ISTEGE BAGLI" "Wireshark / TShark" "Kurulu degil (normal kullanim ve ilk kesif icin gerekmez)" ""
}

Write-Host ""
if ($missingRequired -eq 0) {
    Write-Host "SONUC: Tum zorunlu bilesenler HAZIR."
    exit 0
} else {
    Write-Host "SONUC: $missingRequired zorunlu bilesen EKSIK. Yukaridaki cozum adimlarini izleyin."
    exit 1
}
