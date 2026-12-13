# Windows Release & Distribution Guide

## Distribution Modes
1. **Primary — Standalone Windows Executable (`aula-desktop-tauri.exe`)**
   - Embedded production React/TypeScript frontend (`custom-protocol` feature).
   - Requires Windows 11 x64 with Evergreen WebView2 Runtime (pre-installed on Windows 11).
   - No Node.js, Rust, or development server required for end users.
2. **Secondary — Per-User NSIS Installer (`setup.exe`)**
   - Configured in `apps/aula-desktop/src-tauri/tauri.conf.json` with `installMode: "currentUser"` and `webviewInstallMode: { "type": "offlineInstaller" }` for offline environments.

## Clean Reproducible Release Steps
1. Build from a neutral directory path (e.g. `C:\build\SystemCore`) with source-path remapping so local user paths are never embedded in binaries:
   ```powershell
   $env:RUSTFLAGS = "--remap-path-prefix=$PWD=SystemCore --remap-path-prefix=$env:USERPROFILE\.cargo=cargo"
   ```
2. Verify both Rust manifests and the frontend:
   ```powershell
   cargo fmt --all -- --check
   cargo check --workspace --all-targets --locked
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   cd apps\aula-desktop
   npm ci
   npm run test:gate
   npm run build
   ```
3. Produce the primary standalone executable or secondary NSIS installer:
   ```powershell
   npm run build:desktop
   # or for NSIS installer:
   npm run build:installer
   ```
4. Generate SHA-256 checksums:
   ```powershell
   Get-FileHash .\src-tauri\target\release\aula-desktop-tauri.exe -Algorithm SHA256
   ```
5. Run privacy scanning on source and release artifacts (`scripts/scan-privacy.ps1`).

## Authenticode Signing & SmartScreen Notice
- Optional Authenticode signing (`signtool.exe` with timestamp server) can be applied to the `.exe` and NSIS `setup.exe` using an external certificate not stored in Git.
- **Important**: Unsigned executables will trigger Microsoft Defender SmartScreen warnings on Windows. Even signed executables without established SmartScreen reputation may prompt initially. Never instruct users to disable Windows security protections.
- Verify `LICENSE-MIT`, `LICENSE-APACHE`, and `THIRD_PARTY_NOTICES.md` accompany every release.
