# Quickstart on Windows 11 x64

## End Users
1. Download the standalone `aula-desktop-tauri.exe` (or run the per-user NSIS installer `setup.exe`).
2. Launch **SystemCore** (no Rust, Node.js, or internet connection required).
3. In the **Devices** tab, click **Scan Bluetooth & USB**.
4. Select your keyboard and click **Select & Analyze**.
   - If your Bluetooth keyboard shows **Unpaired**, open Windows Bluetooth Settings (`ms-settings:bluetooth`), complete pairing, and click **Scan Bluetooth & USB** again.
   - If two identical keyboards appear, power off one unit temporarily before unlocking any write controls.
5. Inspect your device's verified capabilities, standard battery readout (if exposed), and local profile.

## Developers
1. Run the read-only environment check:
   ```powershell
   powershell -ExecutionPolicy Bypass -File .\scripts\doctor.ps1
   ```
2. Install frontend dependencies once:
   ```powershell
   cd apps\aula-desktop
   npm ci
   ```
3. Launch development mode:
   ```powershell
   npm run tauri dev
   ```
4. For full prerequisites, versions, and troubleshooting, see [SETUP.txt](../SETUP.txt).
