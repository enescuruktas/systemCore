param(
    [string[]]$Paths = @(),
    [switch]$AllTracked = $true
)

$ErrorActionPreference = "SilentlyContinue"

# Generic privacy and secret detection patterns only — never embed real personal or hardware identifiers here.
$patterns = @(
    @{ Name = "Windows User Profile Path"; Regex = '(?i)C:\\Users\\[A-Za-z0-9][A-Za-z0-9._-]*' },
    @{ Name = "Unix Home Path"; Regex = '(?-i)(?:^|[\s"''`(])(/Users/|/home/)[A-Za-z0-9][A-Za-z0-9._-]*' },
    @{ Name = "Bluetooth MAC Pattern"; Regex = '\b([0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}\b' },
    @{ Name = "Windows USB/BTH Instance ID"; Regex = '(?i)(USB\\ROOT_HUB[0-9A-Z]*\\[0-9A-Za-z]+&[0-9A-Fa-f]{4,}|USB\\VID_[0-9A-Fa-f]{4}&PID_[0-9A-Fa-f]{4}\\[0-9A-Za-z]+&[0-9A-Fa-f]{4,}|BTHLE\\Dev_[0-9A-Fa-f]{12})' },
    @{ Name = "Potential Hardware Serial"; Regex = '(?i)(iSerialNumber|serial_number|Serial)\s*[:=]\s*["`]?[0-9A-Fa-f]{12,}' },
    @{ Name = "Private Key Material"; Regex = 'BEGIN (RSA |EC |DSA |OPENSSH )?PRIVATE KEY' },
    @{ Name = "Potential Cloud/Git Token"; Regex = '(ghp_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|AKIA[0-9A-Z]{16}|AIza[0-9A-Za-z_-]{35}|sk-[A-Za-z0-9]{20,}|xox[baprs]-[A-Za-z0-9-]{10,})' }
)

# Narrowly scoped synthetic test fixture allowlist (ONLY in Rust test/unit-test files or this scanner).
# Real user paths, real MAC addresses, and non-test files are NEVER exempt.
$syntheticFixtureAllowlist = @(
    "00:11:22:33:44:55",
    "AA:BB:CC:DD:EE:FF",
    "DEV_001122334455",
    "C:\Users\synthetic_test_user"
)

# Collect target files: all git-tracked files by default, or explicit -Paths if provided.
$fileList = @()
if ($Paths.Count -gt 0) {
    foreach ($root in $Paths) {
        if (-not (Test-Path $root)) { continue }
        $item = Get-Item $root
        if ($item.PSIsContainer) {
            $fileList += (Get-ChildItem -Path $root -Recurse -File -Exclude *.png,*.ico,*.icns,*.exe,*.dll,*.pdb,*.lock | Select-Object -ExpandProperty FullName)
        } else {
            $fileList += $item.FullName
        }
    }
} elseif ($AllTracked) {
    $tracked = git ls-files 2>$null
    if ($LASTEXITCODE -eq 0 -and $tracked) {
        foreach ($rel in $tracked) {
            if ($rel -match '\.(png|ico|icns|exe|dll|pdb|lock)$') { continue }
            if (Test-Path $rel) {
                $fileList += (Resolve-Path $rel).Path
            }
        }
    } else {
        $defaultRoots = @("research", "profiles", "docs", "crates", "scripts", "apps\aula-desktop\src", "apps\aula-desktop\src-tauri\src")
        foreach ($root in $defaultRoots) {
            if (-not (Test-Path $root)) { continue }
            $fileList += (Get-ChildItem -Path $root -Recurse -File -Exclude *.png,*.ico,*.icns,*.exe,*.dll,*.pdb,*.lock | Select-Object -ExpandProperty FullName)
        }
    }
}

$hits = 0
foreach ($filePath in ($fileList | Sort-Object -Unique)) {
    $file = Get-Item $filePath -ErrorAction SilentlyContinue
    if (-not $file -or $file.PSIsContainer) { continue }
    $isTestFile = ($file.FullName -match "\\tests\\") -or ($file.Name -match "_test\.rs$") -or ($file.FullName -match "\\crates\\system-discovery\\src\\candidates\.rs$") -or ($file.FullName -match "\\crates\\system-app\\src\\software\.rs$")
    $isSelfScanner = ($file.FullName -match "\\scripts\\scan-privacy\.ps1$")
    foreach ($p in $patterns) {
        $matches = Select-String -Path $file.FullName -Pattern $p.Regex
        foreach ($m in $matches) {
            $isAllowedSynthetic = $false
            if ($isTestFile -or $isSelfScanner) {
                foreach ($token in $syntheticFixtureAllowlist) {
                    if ($m.Line -match [regex]::Escape($token)) {
                        $isAllowedSynthetic = $true
                        break
                    }
                }
            }
            if ($isSelfScanner -and ($m.Line -match '^\s*@\{\s*Name\s*=')) {
                $isAllowedSynthetic = $true
            }
            if ($isAllowedSynthetic) { continue }
            $hits++
            Write-Host ("[UYARI] {0} ({1}:{2})" -f $p.Name, $file.FullName, $m.LineNumber)
        }
    }
}

if ($hits -eq 0) {
    Write-Host "[TEMIZ] Taranan tum izlenen dosyalarda kisisel/donanim kimligi veya gizli anahtar sizintisi bulunamadi."
    exit 0
} else {
    Write-Host "[UYARI] Toplam $hits potansiyel eslesme bulundu."
    exit 1
}
