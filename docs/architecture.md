# SystemCore Architecture

## 1. Layered Design & Dependency Graph

SystemCore is structured as a Cargo workspace with strict unidirectional dependencies so discovery, transport, protocol parsing, vendor logic, and presentation remain decoupled:

```text
system-cli (binary: system-core)
  ├── system-diagnostics
  │     ├── system-discovery
  │     │     ├── system-platform-windows
  │     │     ├── system-devices
  │     │     └── system-core
  │     ├── system-transport
  │     │     ├── system-platform-windows
  │     │     ├── system-protocol
  │     │     └── system-core
  │     ├── system-protocol
  │     │     └── system-core
  │     ├── system-devices
  │     │     ├── system-protocol
  │     │     └── system-core
  │     └── system-core
  └── system-core
```

### Key Architectural Invariants

1. **Dependency Inversion**: `system-core` defines `HardwareDiscoveryProvider`, `HidTransport`, `DeviceProfile`, and `ProtocolCodec`. Higher layers depend on traits and domain models, not concrete Win32 handles or vendor structures.
2. **Unsafe Isolation**: All Win32/COM/HID FFI calls live in `system-platform-windows` behind RAII guards (`SafeHandle`, `DeviceInfoSet`, `PreparsedData`, `ComGuard`) with explicit `// SAFETY:` documentation.
3. **Capability & Provenance Modeling**:
   - Every capability reports `Supported`, `Unsupported`, `AccessDenied`, or `Unknown`.
   - Every telemetry field carries a `DataProvenance` (`Measured`, `Estimated`, `Cached`, `Unverified`, `Unavailable`). Missing values remain `None`—never fabricated.
4. **Descriptor Provenance**:
   - `DescriptorSource::UsbRawDescriptor`: Directly retrieved from USB bus/device descriptor transfer.
   - `DescriptorSource::WindowsHidApiReconstructed`: Reconstructed by HIDAPI from Windows `HidP_GetCaps` / value & button caps (not necessarily byte-identical to USB wire descriptor).
   - `DescriptorSource::WindowsPreparsedCapsOnly`: Synthesized capability summary from `HidD_GetPreparsedData` / `HidP_GetCaps`.
   - `DescriptorSource::Unavailable`: Access denied or device does not expose a readable descriptor.
5. **GUI Readiness (Future Tauri + React)**:
   - All domain structs and diagnostic snapshots implement `serde::Serialize` and `serde::Deserialize`.
   - `system-cli` is a thin adapter; a future `system-daemon` or Tauri backend crate can invoke `system-discovery`, `system-diagnostics`, and `system-devices` directly without refactoring engine logic.

## 2. Technology Choices (Verified for Windows 11 x64 MSVC / Rust 1.100.1)

| Crate | Purpose | Rationale |
|---|---|---|
| `windows` | Win32 SetupAPI, CfgMgr32, HID, FileSystem, IO, Bluetooth, Core Audio COM | Official Microsoft bindings with ergonomic COM wrappers for WASAPI `IMMDeviceEnumerator` and direct Win32 calls. |
| `hidapi` | Cross-check HID enumeration & Windows reconstructed report descriptor | Maintained Rust bindings to libusb/hidapi; compiles cleanly with MSVC and complements direct Win32 overlapped HID I/O. |
| `serde` / `serde_json` | Structured serialization & JSON diagnostics export | Standard zero-boilerplate serialization for CLI JSON output and future GUI IPC. |
| `thiserror` | Strongly typed library error hierarchy | Clean, structured error enums across workspace crates. |
| `tracing` / `tracing-subscriber` | Structured diagnostics logging | Level-filtered stderr logging that keeps stdout clean for machine-readable `--json` output. |
| `time` | RFC 3339 UTC timestamps | Actively maintained alternative to `chrono` (avoids unmaintained advisory `RUSTSEC-2026-0543`). |
| `clap` | CLI parsing & validation | Derive-based strongly typed CLI with explicit hex VID/PID parsing and validation. |

*Deferred to Phase 2+*: `rusb` / WinUSB (`winusb.dll` bindings) are intentionally not added as unused Phase 1 dependencies until raw USB control transfers or non-HID vendor endpoints are actively targeted.

## 3. Extension Points for Lower-Level Access (Phase 2+)

SystemCore does not treat standard Win32 user-mode APIs as its final ceiling, while avoiding unnecessary driver installs or firmware changes in Phase 1:

1. **Direct USB Control Transfers & Raw Descriptors (WinUSB / USB Hub IOCTLs)**:
   - Extension point: `system-platform-windows::usb_ioctl` and a future `UsbTransport` trait in `system-core` / `system-transport`.
   - Use case: Reading verbatim USB configuration/HID report descriptors via `IOCTL_USB_GET_DESCRIPTOR_FROM_NODE_CONNECTION` (read-only on parent hub) or vendor-specific control transfers via WinUSB when standard HID class driver filters or hides endpoints.
   - Risk/Tradeoff: Installing WinUSB over an existing vendor/audio composite interface detaches the standard Windows class driver for that interface and requires Administrator elevation + explicit user consent.
2. **Custom Vendor IOCTLs & Kernel-Mode Drivers**:
   - Extension point: `IoctlTransport` trait in `system-core` backed by `DeviceIoControl` in `system-platform-windows`.
   - Use case: Accessing EC/SMBus/MSR/super-I/O sensors, fan controllers, or undocumented driver interfaces when no signed user-mode API exists.
   - Risk/Tradeoff: Requires Administrator privileges; custom kernel drivers require EV code signing (or test-signing mode) on Windows 11 x64 and carry BSOD/security risk if improperly validated.
3. **Firmware Analysis & Physical Bus Access**:
   - Extension point: Offline binary/firmware analyzers under `system-protocol` / `research/tools` (strictly read-only static inspection first; flashing always gated behind explicit confirmation and checksum/recovery verification).
