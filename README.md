# SystemCore

SystemCore is an offline-first, open-source Windows hardware management and protocol intelligence platform built with Rust, Tauri, React, and TypeScript.

---

## Choose Your Journey

### 1. End User (Windows Executable / Installer)
- Launch **SystemCore** (no Rust, Node.js, IDE, AI subscription, or dev server required).
- Select your Bluetooth Classic, Bluetooth LE, or USB keyboard from the **Devices** screen.
- SystemCore inspects accessible standard capabilities (e.g., BLE Battery Service `0x180F`, Device Information Service `0x180A`, Windows PnP battery, HID metadata), matches verified protocol signatures, saves a local profile under `%LOCALAPPDATA%\SystemCore\`, and opens only the controls verified for your device and transport.

### 2. AI-Assisted Developer / Device Integrator
- Validate your environment with `scripts/doctor.ps1` (read-only).
- Discover your device and export **Sanitized Public Diagnostics**.
- Paste `AI_DEVICE_PROMPT.txt` and your sanitized diagnostic JSON into any coding assistant to scaffold a validated profile or adapter without modifying the shared core.
- See [SETUP.txt](SETUP.txt) and [docs/add-device.md](docs/add-device.md).

---

## Mode & Capability Matrix

| Device / Mode | Discovery | Standard Telemetry | Vendor Control (RGB / Keymap / Macro) | Verification Status |
|---|---|---|---|---|
| **AULA F87 Pro (USB Wired `258A:010C`)** | Supported | HID metadata, `0x82` fingerprint | RGB, Per-Key, Side Light, Keymap, Fn, Macros, Sleep, Debounce, Reactive | Verified on physical wired hardware (`2026-12-13`) |
| **Bluetooth LE Keyboards (HOGP `0x1812`)** | WinRT BLE + `DeviceWatcher` | Standard BAS (`0x180F`/`0x2A19`), DIS (`0x180A`) | Locked unless a verified protocol adapter exists for BLE | Standard WinRT inspection implemented; hardware acceptance pending |
| **Bluetooth Classic Keyboards** | WinRT Classic + PnP | Windows PnP battery (`DEVPKEY_Bluetooth_Battery`) & CoD | Locked unless a verified protocol adapter exists for Classic | Standard WinRT/PnP inspection implemented; hardware acceptance pending |
| **Gamepower ULTIMA (`0600:036C` / `05D6:000A`)** | USB / BT | BT PnP battery; 2.4 GHz battery `Unknown` | None (closed read-only research) | Closed reference case |

> **Honest Bluetooth Boundary:** Windows typing input working over Bluetooth does **not** mean a vendor RGB or macro channel is exposed. SystemCore never sends unverified manufacturer commands over Bluetooth.

---

## Workspace Layout

| Path | Responsibility |
|---|---|
| `crates/system-core` | Pure domain models, capability & provenance types, SHA-256, safety tokens, adapter traits |
| `crates/system-app` | Shared application layer: discovery orchestration, `CommandPolicyGate`, Bluetooth onboarding, `%LOCALAPPDATA%/SystemCore` persistence, sanitized diagnostics, AULA bridge |
| `crates/system-platform-windows` | Isolated Win32/WinRT/SetupAPI/HID/WinUSB/Core Audio bindings & RAII guards |
| `crates/system-discovery` | Hardware enumeration, physical candidate correlation, opaque runtime IDs |
| `crates/system-transport` | Overlapped HID, WinUSB, narrow read-only GATT transport, and deterministic mocks |
| `crates/system-protocol` | Pure binary parsers (HID/USB descriptors, USBPcap, packet framing) |
| `crates/system-devices` | Extended `DeviceRegistry`, JSON `ProtocolProfile` validator, deterministic `ProtocolCatalog`, `ProtocolAnalyzer` |
| `crates/system-device-aula` | Hardened wired AULA F87 Pro protocol, layout, reactive streaming, and backups |
| `crates/system-diagnostics` | Local developer diagnostics and controlled read-only probing |
| `crates/system-cli` | Thin CLI client (`system-core app ...` product commands + developer research commands) |
| `apps/aula-desktop` | Tauri v2 + React/TypeScript universal desktop application |
| `profiles/{schema,builtin}` | Versioned JSON profile schema and reviewed builtin profiles |
| `templates/{profile,adapter}` | Safe read-only profile and mock-tested adapter templates |
| `scripts/` | `doctor.ps1`, `new-device.ps1`, `scan-privacy.ps1` |
| `docs/` | Architecture baseline, quickstart, device integration, verification, privacy, release |

---

## Documentation
- [SETUP.txt](SETUP.txt) — Complete Windows setup & troubleshooting
- [docs/architecture-baseline-v1.md](docs/architecture-baseline-v1.md) — Implemented architecture baseline v1
- [docs/quickstart-windows.md](docs/quickstart-windows.md) — Quickstart for Windows 11 x64
- [docs/add-device.md](docs/add-device.md) — Adding a new device safely
- [docs/protocol-verification.md](docs/protocol-verification.md) — Protocol & physical hardware acceptance criteria
- [docs/privacy.md](docs/privacy.md) — Privacy & diagnostic hygiene policy
- [docs/release-windows.md](docs/release-windows.md) — Standalone EXE & NSIS installer release guide
- [AGENTS.md](AGENTS.md) — Permanent engineering, safety, and verification rules
