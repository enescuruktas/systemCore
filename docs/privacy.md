# Privacy & Diagnostic Hygiene Policy

## What Never Leaves the Machine or Enters Git
- Bluetooth MAC addresses
- Physical device serial numbers (including BLE DIS `0x2A25`)
- Windows PnP device instance IDs (`USB\...`, `HID\...`, `BTHENUM\...`)
- Windows `ContainerId` GUIDs
- User-renamed Bluetooth device names (treated as potentially personal)
- Windows usernames or machine paths (`%USERPROFILE%\...`)
- Keystroke logs, macro text payloads, or raw USBPcap/HID packet bodies
- OS Bluetooth pairing secrets or link keys

## Runtime Storage Separation
- Runtime bindings, validated local profiles, preferences, presets, and backups are stored under `%LOCALAPPDATA%\SystemCore\`.
- Legacy `%APPDATA%\SystemCore\aula` data is never modified or deleted; migration is strictly opt-in and non-destructive.
- Active hardware write authorization is NEVER persisted across launches.

## Pre-Share & Pre-Release Privacy Scan
Run:
```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\scan-privacy.ps1
```
Also scan any exported diagnostic JSON and any release `.exe` / installer before publishing.
