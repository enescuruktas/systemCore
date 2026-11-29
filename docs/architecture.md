# SystemCore — Product Architecture

This document defines both the **verified current architecture** of SystemCore and the **target general-purpose product architecture** for evolving SystemCore into a modular Windows system management, hardware interaction, diagnostics, and automation platform.

---

## 1. Verified Current Architecture (Baseline)

SystemCore is a Rust Edition 2024 Cargo workspace structured as a strict directed acyclic graph (DAG) with zero circular dependencies and strict isolation of Win32 `unsafe` code:

```text
system-cli (binary: system-core)
  ├── system-diagnostics
  │     ├── system-discovery
  │     │     ├── system-platform-windows ──► system-core
  │     │     ├── system-devices ───────────► system-core
  │     │     ├── system-protocol ──────────► system-core
  │     │     └── system-core
  │     ├── system-transport
  │     │     ├── system-platform-windows ──► system-core
  │     │     └── system-core
  │     ├── system-protocol ────────────────► system-core
  │     └── system-core
  ├── system-discovery
  ├── system-protocol
  └── system-core
```

### Verified Invariants

- **OS & Unsafe Isolation**: All Win32, COM, SetupAPI, HID, USB Hub IOCTL, and WinUSB `unsafe` FFI calls live exclusively in `system-platform-windows`, guarded by RAII wrappers (`SafeHandle`, `DeviceInfoSet`, `PreparsedData`, `ComGuard`, `WinUsbHandle`) and `// SAFETY:` invariants. `system-diagnostics` and `system-cli` have zero direct dependency on `system-platform-windows`.
- **Vendor Independence**: `system-core`, `system-platform-windows`, `system-discovery`, `system-transport`, `system-protocol`, `system-diagnostics`, and `system-cli` contain no vendor-specific quirks or hardcoded device branches. Device intelligence is strictly isolated inside `system-devices` behind `DeviceProfile` and `DeviceRegistry`.
- **Explicit Capabilities & Provenance**: Every capability distinguishes `Supported`, `Unsupported`, `AccessDenied`, and `Unknown`; every telemetry field wraps `TelemetryValue<T>` with `DataProvenance` (`Measured`, `Estimated`, `Cached`, `Unverified`, `Unavailable`).
- **Descriptor Provenance**: Verbatim USB wire descriptors (`DescriptorSource::UsbRawDescriptor`) are never conflated with Windows HIDAPI reconstructed descriptors (`DescriptorSource::WindowsHidApiReconstructed`) or `HidP_GetCaps` summaries (`DescriptorSource::WindowsPreparsedCapsOnly`).

---

## 2. Target General-Purpose Product Architecture

To expand from USB/HID/Audio discovery into a full Windows system management and automation platform **without** introducing microservices or fragile abstractions, SystemCore evolves into a **modular monolith workspace** with clear domain boundaries and a shared Rust engine facade.

### 2.1 Existing & Proposed Crate Responsibilities

| Crate | Status | Responsibility | Allowed Dependencies |
|---|---|---|---|
| `system-core` | **Existing** | Pure domain models (`DeviceIdentity`, `CapabilityMap`, `TelemetryValue`, `SystemEvent`, `CommandRequest`, `PolicyDecision`), error types, and core traits. Zero OS calls, zero vendor logic. | `serde`, `thiserror`, `time` |
| `system-platform-windows` | **Existing** | Audited Win32/COM/WMI/DXGI/WASAPI/SetupAPI/CfgMgr32/PowerProf/SCM/IPHelper/WinUSB bindings and RAII guards, organized into focused submodules (`hid`, `usb`, `winusb`, `setupapi`, `audio`, `display`, `network`, `process`, `power`, `telemetry`, `events`). | `system-core`, `windows`, `tracing` |
| `system-protocol` | **Existing** | Untrusted binary/wire codecs: HID descriptors, USB descriptors, USBPcap, DDC/CI VCP parsing, verified peripheral frame codecs, and research/diff utilities. | `system-core`, `serde` |
| `system-transport` | **Existing** | Communication channel implementations: Win32 overlapped HID, HIDAPI descriptor reader, WinUSB, future serial/BLE GATT/IOCTL transports, and deterministic mock transports. | `system-core`, `system-platform-windows`, `hidapi`, `tracing` |
| `system-discovery` | **Existing** | Hardware & system inventory discovery, identity normalization, composite container topology correlation, and device lifecycle state tracking. | `system-core`, `system-platform-windows`, `system-protocol`, `system-devices`, `tracing` |
| `system-devices` | **Existing** | Extensible `DeviceRegistry` and verified device/peripheral profiles (headsets, mice, keyboards, controllers, supported RGB devices). | `system-core`, `system-protocol` |
| `system-telemetry` | **Proposed (M3)** | Domain-level polling/streaming collectors for CPU, GPU, memory, storage, thermal/sensor telemetry, network interfaces, processes, and Windows services with provenance & rate limiting. | `system-core`, `system-platform-windows`, `tracing` |
| `system-control` | **Proposed (M2)** | Safe, policy-checked system actuators: audio device/per-app volume & routing, display brightness/DDC-CI/mode control, power plan & performance tuning, Windows service control, and verified peripheral actions. | `system-core`, `system-platform-windows`, `system-transport`, `system-devices`, `tracing` |
| `system-automation` | **Proposed (M4)** | Event-driven rule engine (`Trigger -> Condition -> Action`), cooldown/debounce guards, dry-run evaluation, persistent versioned configuration, and execution audit logs. | `system-core`, `system-discovery`, `system-telemetry`, `system-control`, `serde`, `tracing` |
| `system-diagnostics` | **Existing** | Structured logging setup, read-only probing, passive monitoring, protocol research workflows, capture dissection, and redacted diagnostic bundle export. | `system-core`, `system-discovery`, `system-transport`, `system-protocol`, `tracing` |
| `system-engine` | **Proposed (M1)** | Unified application facade (`SystemCoreEngine`) owning registries, event bus, command dispatcher, lifecycle manager, and privilege checker. Shared identically by CLI, future Tauri backend, and optional helper. | All library crates above (never `system-platform-windows` directly) |
| `system-cli` | **Existing** | Thin CLI frontend (`system-core`) parsing arguments and formatting human/JSON output via `system-engine` / library crates. | `system-core`, `system-engine` (or domain crates), `clap`, `serde_json` |
| `apps/desktop` (`system-gui`) | **Proposed (M5)** | Tauri v2 + React + TypeScript desktop frontend embedding `system-engine` in its Rust backend via typed IPC commands and event streams. Zero OS/hardware logic in TypeScript. | `system-engine`, `system-core`, Tauri |

### 2.2 Dependency Direction Rules

1. Arrows strictly point **downward** toward `system-core`.
2. Only `system-platform-windows` links directly to the `windows` crate (and `system-transport` encapsulates `hidapi`).
3. Higher-level crates (`system-diagnostics`, `system-automation`, `system-engine`, `system-cli`, `apps/desktop`) depend on **traits and DTOs** in `system-core` and domain crates, never on raw `HANDLE`s, `GUID`s, or Win32 structs.
4. `system-devices` remains leaf-extensible: adding a new hardware manufacturer or peripheral never modifies `system-core`, `system-platform-windows`, `system-transport`, or existing profiles.

---

## 3. Core Architectural Subsystems

### 3.1 Platform Abstraction

`system-platform-windows` exposes narrow, idiomatic, RAII-safe functions and traits behind `#[cfg(windows)]` boundaries so higher crates remain testable with deterministic mocks:

- **Audio**: WASAPI `IMMDeviceEnumerator`, `IAudioEndpointVolume`, `IPolicyConfig` (documented/guarded), and `IAudioSessionManager2` for per-application volume/mute/routing.
- **Display**: DXGI adapter/output enumeration, `QueryDisplayConfig`/`SetDisplayConfig`, and `dxva2` Physical Monitor DDC/CI (`GetVCPFeatureAndVCPFeatureReply` / `SetVCPFeature`) with explicit timeouts and retry bounds.
- **System Telemetry**: `GetSystemTimes`, `GlobalMemoryStatusEx`, PDH counters, DXGI/NVML/ADL/D3DKMT GPU counters (with graceful `Unavailable` fallback), IP Helper API (`GetAdaptersAddresses`, `GetIfTable2`), Toolhelp/QueryFullProcessImageName, and Service Control Manager (`OpenSCManagerW` with `SC_MANAGER_ENUMERATE_SERVICE` read-only default).
- **Power**: `PowerGetActiveScheme`, `PowerSetActiveScheme`, `GetSystemPowerStatus`, and `RegisterPowerSettingNotification`.
- **Events**: `CM_Register_Notification` (PnP device arrival/removal), `IMMNotificationClient` (audio endpoint/default changes), and WTS session lock/unlock events.

### 3.2 Device Capability Contracts & Detection

Extend `Capability` and `CapabilityMap` cleanly with structured metadata:

- **Capability States**: Preserve the 4-state contract (`Supported`, `Unsupported`, `AccessDenied`, `Unknown`).
- **Capability Metadata** (planned extension): Associate each capability with `AccessMode` (`ReadOnly`, `Mutating`, `PrivilegedMutating`) and `RequiredPrivilege` (`StandardUser`, `Administrator`, `KernelDriver`).
- **Two-Stage Detection**:
  1. **Runtime OS/Transport Probing**: Platform and transport layers determine actual OS access (`Supported`, `Unsupported`, or `AccessDenied`).
  2. **Profile Enrichment**: `DeviceRegistry` enriches matched devices with verified protocol knowledge, **strictly preserving** any runtime `AccessDenied` state so profiles can never mask OS permission errors.

### 3.3 Transport & Protocol Abstractions

- **Existing Transports**: `HidTransport` (overlapped Win32 HID + HIDAPI descriptor reader) and `DirectUsbTransport` (WinUSB overlapped EP0 & pipe I/O), each paired with deterministic mock implementations (`MockHidTransport`, `MockDirectUsbTransport`).
- **Future Transports**:
  - `BleGattTransport` (Windows WinRT GATT read/notify for standard Battery Service `0x180F` and verified vendor characteristics).
  - `IoctlTransport` (typed `DeviceIoControl` wrapper with explicit input/output size bounds, used only for documented or signed driver interfaces).
- **Protocol Separation**: All wire parsing and framing live in `system-protocol` (`ProtocolCodec`) as pure functions over `&[u8]` slices so parsers can be unit-tested and fuzz-tested without OS handles.

### 3.4 Telemetry & Event Models

- **Pull Telemetry (`TelemetrySnapshot`)**: Every sensor/counter returns `TelemetryValue<T>` containing `value: Option<T>`, `provenance: DataProvenance`, `observed_at_utc`, and `note`. Polling intervals are bounded and coalesced so multiple UI views or automation rules never hammer hardware or WMI.
- **Push Events (`SystemEvent`)**: Typed broadcast channel (`tokio::sync::broadcast` or bounded `crossbeam`/`std::sync::mpsc` ring when async runtime is introduced in M1) carrying normalized domain events:
  - `DeviceArrived(DeviceIdentity)` / `DeviceRemoved { instance_id, vid_pid }`
  - `AudioDefaultChanged { flow, endpoint_id }` / `AudioSessionChanged`
  - `DisplayTopologyChanged`
  - `PowerStateChanged { ac_online, battery_percent, active_plan }`
  - `NetworkLinkChanged`
  - `RuleTriggered { rule_id, actions_executed }`

### 3.5 Command Execution & Safety Pipeline

Every mutating operation flows through a unified `CommandDispatcher` in `system-engine` rather than ad-hoc calls from CLI or UI:

```text
CommandRequest
  ──► Schema & Bounds Validation
  ──► Capability Check (must be Supported, not Unknown/Unsupported)
  ──► Privilege & Safety Policy Gate (read-only mode / confirmation / elevation check)
  ──► Dry-Run Support (optional preview without side effects)
  ──► Provider Execution (bounded timeout + cancellation token)
  ──► Structured Audit Log + CommandResult (typed outcome, before/after snapshot)
```

### 3.6 Device Lifecycle Management

A `DeviceManager` in `system-discovery` / `system-engine` tracks live device state transitions:

- `Discovered -> Active -> Disconnected -> Removed` (with `AccessDenied` and `Faulted` error states).
- On `CM_Register_Notification` removal or `ERROR_DEVICE_NOT_CONNECTED`, active transport handles are immediately closed and invalidated (preventing stale handles or tight reconnect loops).
- Reconnection uses bounded exponential backoff and re-runs capability detection rather than assuming capabilities persisted across firmware/mode changes (e.g., dual-mode 2.4 GHz vs Bluetooth headsets).

### 3.7 Extensibility & Provider Registration

All major domains use trait-based registries owned by `SystemCoreEngine`:

- `DeviceRegistry`: `Vec<Box<dyn DeviceProfile>>` (already implemented).
- `DiscoveryRegistry`: pluggable `HardwareDiscoveryProvider` instances (USB, HID, Audio, Bluetooth, Display, Network, Storage).
- `TelemetryRegistry`: pluggable `TelemetryProvider` collectors (CPU, GPU, Memory, Sensors, Processes, Services).
- `ControlRegistry`: pluggable `ControlProvider` executors (Audio, Display, Power, Services, Verified Peripherals).
- `AutomationRegistry`: pluggable `TriggerEvaluator` and `ActionExecutor` implementations.

This enables incremental delivery of new subsystems without modifying engine plumbing and keeps every provider independently mockable.

### 3.8 Configuration & Persistence

- **Location**: `%APPDATA%\SystemCore\` for user configuration (`config.toml`, `rules.toml`, `profiles/`), `%LOCALAPPDATA%\SystemCore\logs\` for rotating diagnostic logs and ephemeral caches. Never store machine-specific state in the repository directory.
- **Schema Versioning**: Every persisted config file carries `schema_version` with explicit forward/backward migration helpers.
- **Atomic Writes**: Write to a sibling temp file, flush, and atomically rename so crashes or power loss never corrupt user rules or settings.
- **Secrets**: SystemCore stores no plaintext credentials; if future integrations need tokens, delegate to Windows Credential Manager (`CredWriteW` / DPAPI).

### 3.9 Logging & Diagnostics

- **Structured Tracing**: `tracing` emits structured events to `stderr` (for CLI, keeping `stdout` pristine for `--json`) and optional rolling JSON/text log files for the desktop app.
- **Redacted Diagnostic Bundles**: `system-diagnostics` exports versioned JSON snapshots containing host OS metadata, capability maps, topology groups, recent structured errors, and sanitized configuration—explicitly redacting host usernames, sensitive environment variables, and full process command-line secrets.

### 3.10 Testing Strategy

1. **Pure Unit Tests**: Domain invariants (`CapabilityMap`, `DataProvenance`), rule engine evaluation, config migration, and CLI argument validation.
2. **Untrusted-Input Boundary Tests**: Malformed, truncated, zero-length, overflow, and non-ASCII UTF-8 inputs across all `system-protocol` parsers (HID descriptors, USB descriptors, USBPcap, hex/GUID parsers).
3. **Deterministic Mock Transport & Provider Tests**: `MockHidTransport`, `MockDirectUsbTransport`, and future mock audio/display/telemetry providers exercising timeouts, cooperative cancellation, disconnect cleanup, and error propagation.
4. **End-to-End Pipeline Integration Tests**: Full discovery -> profile enrichment -> monitor/probe/command -> JSON export flows without requiring physical peripherals.
5. **Manual / Live Hardware Verification**: Explicitly separated from automated CI results; verified on real Windows hardware for read-only discovery, non-admin degradation, and target peripheral protocols.

### 3.11 Desktop Application Integration (Future Tauri + React)

- **Thin Frontend**: React + TypeScript renders inventory tables, telemetry charts, capability badges (`Measured` / `Unavailable` / `AccessDenied`), audio/display controls, and rule editors. It holds zero Windows or protocol logic.
- **Shared Rust Core**: The Tauri Rust backend instantiates `SystemCoreEngine` directly in-process, exposing strongly typed `#[tauri::command]` endpoints that mirror `system-cli` commands and forwarding `SystemEvent` updates via Tauri's event emitter.
- **Consistency Guarantee**: CLI and Desktop UI share the exact same domain DTOs, safety gates, capability policies, and error hierarchy.

---

## 4. Evaluation: Is a Separate Privileged Windows Service Needed?

### Engineering Decision: **Do NOT introduce a privileged Windows Service prematurely.**

#### Analysis

| Architectural Option | Pros | Cons / Risks |
|---|---|---|
| **Option A: In-Process Non-Admin Engine (Recommended for M1–M5)** | Zero installation friction; runs entirely in user session (required anyway for per-user WASAPI audio sessions, DDC/CI displays, and desktop tray UI); minimal attack surface; fast development & debugging. | Cannot perform Admin-only actions (Windows Service start/stop, live USBPcap capture, kernel driver IOCTLs) without elevating. |
| **Option B: In-Process Engine + On-Demand Elevated Helper (`system-helper.exe`) (Recommended for M6)** | Keeps main app & GUI unprivileged; triggers standard Windows UAC prompt only for explicit admin commands; zero persistent privileged attack surface. | Each privileged action requires explicit UAC consent (not suitable for unattended background admin polling). |
| **Option C: Persistent LocalSystem Windows Service + Named Pipe IPC (Deferred to M6+/M7 only when justified)** | Enables unattended background automation (e.g., fan/sensor control, service recovery, continuous privileged telemetry across user sessions) without repeated UAC prompts. | Significant security surface: requires strict Named Pipe DACL (`BUILTIN\Administrators` / authenticated local user allowlist), command allowlisting, signed IPC contract, crash supervision, installer/updater lifecycle, and Session 0 isolation bridging (Session 0 cannot directly touch user WASAPI/display sessions!). |

#### Concrete Trigger Criteria for Introducing a Privileged Service Later

Introduce a dedicated Windows Service **only** when at least one of the following requirements becomes active:
1. Continuous background automation must run when no interactive user is logged in or without per-action UAC prompts.
2. Verified kernel-assisted motherboard/EC/SMBus/MSR sensor polling (M7) requires a persistent privileged broker with strict ACL-gated read-only endpoints.

Until then, **Option A (M1–M5) + Option B on-demand elevated helper (M6)** delivers full capability with dramatically lower security risk and maintenance cost.
