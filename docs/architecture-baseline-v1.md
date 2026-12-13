# SystemCore — Architecture Baseline v1

**Date:** 2026-12-13  
**Target Platform:** Windows 11 x64  
**Architecture Style:** Offline-first Modular Monolith (Rust + Tauri v2 + React/TypeScript)

---

## 1. Layer Topology

```mermaid
flowchart TD
  UI[React/TS Universal UI + Tauri v2 IPC] --> APP[system-app]
  CLI[system-cli app subcommands] --> APP
  DEV[system-cli research/hid/usb/devices] --> DIAG[system-diagnostics]
  APP --> DISC[system-discovery]
  APP --> REG[system-devices]
  APP --> SAFE[CommandPolicyGate]
  APP --> STORE[LocalAppStore %LOCALAPPDATA%/SystemCore]
  APP --> BRIDGE[AulaBridge -> system-device-aula]
  APP --> GATT[system-transport::GattReadOnlyTransport]
  DISC --> WIN[system-platform-windows]
  GATT --> WIN
  BRIDGE --> TR[system-transport]
  REG --> CORE[system-core]
  WIN --> CORE
```

## 2. Implemented Capabilities by Crate
- **`system-core`**: Domain models (`PhysicalTransport`, `InterfaceKind`, `DeviceCategory`, `DeviceFingerprint`, `CapabilityDecision`, `SessionGeneration`, `WriteApprovalToken`), pure BAS 1.1 battery validator (`validate_standard_battery_read`), DIS PnP parser (`parse_ble_pnp_id`), pure-Rust SHA-256 (`sha256_hex`), and `DeviceAdapter` trait.
- **`system-platform-windows`**: WinRT Bluetooth Classic & LE discovery (`bluetooth.rs`, `WinRtGuard`, `WinRtBluetoothWatcher`, `Radio::GetRadiosAsync`), bounded async timeout/cancellation, and strictly allowlisted standard GATT/Classic inspection (no CCCD writes, no arbitrary vendor reads).
- **`system-discovery`**: `correlate_candidates` separating `PhysicalTransport` from `InterfaceKind`, assigning opaque session-salted `runtime_id`s, preserving duplicate physical devices, and retaining `SubsystemDiscoveryError`s.
- **`system-transport`**: `GattReadOnlyTransport` trait + `WindowsGattTransport` + `MockGattTransport` + `MockHidTransport::total_writes()`.
- **`system-devices`**: Extended `DeviceRegistry` with `ProtocolCatalog`, JSON Schema v1 (`profiles/schema/protocol-profile.v1.schema.json`), 4 builtin profiles (`profiles/builtin/`), deterministic `match_fingerprint` (rejecting wrong transport, name-only matches, missing fields, and ambiguous ties), and `ProtocolAnalyzer`.
- **`system-device-aula`**: Hardened `AulaService` with write-lock reset on disconnect/device swap, zero-transfer dry-run `RefreshDevice`, `set_auto_verify_enabled`, lock-free `cancel_active`, single-shot persistent writes (`send_feature_write_once`), full backup pre-validation, and `CachedLocal` origin enforcement.
- **`system-app`**: Shared composition root (`SystemCoreApp`), `CommandPolicyGate`, `AulaBridge`, `%LOCALAPPDATA%\SystemCore\` atomic persistence, opt-in non-destructive `%APPDATA%\SystemCore\aula` migrator, and allowlisted `PublicSanitizedDiagnostic`.
- **`system-cli` & `apps/aula-desktop`**: Thin clients of `system-app`. Desktop app starts in universal device selection, renders capability-gated sections, and preserves all AULA F87 Pro features.

## 3. Justified Deviations from Initial Baseline
1. **Preserved `apps/aula-desktop` directory and `dev.systemcore.aula-desktop` Tauri identifier**: Required by baseline rules to avoid breaking existing builds and local configurations; visible product branding is **SystemCore**.
2. **Embedded builtin JSON profiles via `include_str!`**: Ensures zero-dependency offline startup for standalone executables without external profile directories; unsigned local profiles in `%LOCALAPPDATA%\SystemCore\profiles\` remain strictly restricted to read-only standard adapters.
3. **Builds, automated test execution, and live Bluetooth hardware acceptance deferred**: Per Section 18 execution constraints, no build, test command, dependency install, or hardware command was executed without explicit user approval.
