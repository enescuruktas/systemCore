param(
    [string[]]$Paths = @("research", "profiles", "docs", "crates", "apps\aula-desktop\src")
)

$ErrorActionPreference = "SilentlyContinue"
$patterns = @(
    @{ Name = "Windows User Profile Path"; Regex = "C:\\Users\\[A-Za-z0-9._-]+" },
    @{ Name = "Known Real Container Token"; Regex = "00000000-0000-4000|00000000-0000-4000" },
    @{ Name = "Known Real Hardware Serial"; Regex = "<SYNTHETIC_SERIAL_0001>" },
    @{ Name = "Bluetooth MAC Pattern"; Regex = "([0-9A-Fa-f]{2}:){5}[0-9A-Fa-f]{2}" }
)

# Narrowly scoped synthetic test fixture allowlist (ONLY in Rust test/unit-test files).
# Real user paths, real MAC addresses, and non-test files are NEVER exempt.
$syntheticFixtureAllowlist = @(
    "00:11:22:33:44:55",
    "AA:BB:CC:DD:EE:FF",
    "C:\Users\synthetic_test_user"
)

$hits = 0
foreach ($root in $Paths) {
    if (-not (Test-Path $root)) { continue }
    $files = Get-ChildItem -Path $root -Recurse -File -Exclude *.png,*.ico,*.exe,*.dll,*.pdb
    foreach ($file in $files) {
        $isTestFile = ($file.FullName -match "\\tests\\") -or ($file.Name -match "_test\.rs$") -or ($file.FullName -match "\\crates\\system-discovery\\src\\candidates\.rs$")
        foreach ($p in $patterns) {
            $matches = Select-String -Path $file.FullName -Pattern $p.Regex
            foreach ($m in $matches) {
                $isAllowedSynthetic = $false
                if ($isTestFile) {
                    foreach ($token in $syntheticFixtureAllowlist) {
                        if ($m.Line -match [regex]::Escape($token)) {
                            $isAllowedSynthetic = $true
                            break
                        }
                    }
                }
                if ($isAllowedSynthetic) { continue }
                $hits++
                Write-Host ("[UYARI] {0} ({1}:{2})" -f $p.Name, $file.FullName, $m.LineNumber)
            }
        }
    }
}

if ($hits -eq 0) {
    Write-Host "[TEMIZ] Taranan konumlarda kisisel/ornek kimlik sizintisi bulunamadi."
    exit 0
} else {
    Write-Host "[UYARI] Toplam $hits potansiyel eslesme bulundu."
    exit 1
}
