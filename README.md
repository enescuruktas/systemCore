# SystemCore

SystemCore is an extensible, vendor-independent Windows system management, low-level hardware intelligence, diagnostics, and automation platform written in Rust.

It is designed around strict architectural layering so hardware discovery, native Windows APIs, wire-level protocol parsing, transport I/O, device-specific profiles, and user interfaces (CLI today, Tauri + React desktop app in future milestones) remain decoupled, testable, and safe by default.

## Workspace Layout

| Path | Responsibility |
|---|---|
| `crates/system-core` | Pure domain models, capability & data provenance types, structured error hierarchy, and core traits (`HardwareDiscoveryProvider`, `HidTransport`, `DirectUsbTransport`, `DeviceProfile`, `ProtocolCodec`). Zero Windows APIs or vendor logic. |
| `crates/system-platform-windows` | Isolated native Windows API layer (SetupAPI, Win32 overlapped HID, USB Hub IOCTLs, native `winusb.dll`, Core Audio WASAPI, Bluetooth PnP metadata) behind audited `unsafe` wrappers and RAII guards (`SafeHandle`, `DeviceInfoSet`, `PreparsedData`, `ComGuard`, `WinUsbHandle`). |
| `crates/system-discovery` | Real-time hardware enumeration, VID/PID normalization, container-based composite topology correlation, and USB host controller/hub/port/descriptor discovery. |
| `crates/system-transport` | OS and mock communication channels (Win32 overlapped HID, HIDAPI descriptor reconstruction, native WinUSB direct transport, and deterministic `MockHidTransport` / `MockDirectUsbTransport`). |
| `crates/system-protocol` | Defensive, untrusted-input binary parsers: USB HID 1.11 report descriptors, USB configuration/interface/endpoint descriptors, pure-Rust `LINKTYPE_USBPCAP` dissector, report framing, Windows padding analysis, and statistical/CRC research utilities. |
| `crates/system-devices` | Open/closed `DeviceRegistry` and optional device-specific intelligence profiles (e.g., `GamepowerUltimaProfile` as a reference hardware case). Core infrastructure has zero dependency on any specific vendor. |
| `crates/system-diagnostics` | Structured `tracing` logging (stderr-only), read-only HID & WinUSB diagnostics, passive monitoring, controlled read-only probing, USBPcap/TShark import, and JSON diagnostic exports. |
| `crates/system-cli` | `system-core` binary: argument validation and human/JSON presentation only; all engine logic lives in library crates. |
| `docs/` | Product architecture, prioritized roadmap, security/privilege policy, and kernel/driver feasibility assessment. |
| `research/devices/` | Evidence-based hardware investigation logs separating verified facts from hypotheses. |

## Prerequisites & Build Instructions

- **OS**: Windows 10/11 x64
- **Toolchain**: Rust (Edition 2024, MSVC target `x86_64-pc-windows-msvc`) and Visual Studio Build Tools (C++ workload / Windows SDK)
- **Optional external tools** (only for `.pcapng` fallback or live USB bus capture): Wireshark (`tshark.exe`) and `USBPcap` (`USBPcapCMD.exe`). Classic `LINKTYPE_USBPCAP` `.pcap` files are dissected natively in pure Rust with zero external dependencies.

### Build & Verify

```powershell
# Format check
cargo fmt --all -- --check

# Type check all targets (bins, libs, tests)
cargo check --workspace --all-targets

# Lint with zero warnings allowed
cargo clippy --workspace --all-targets -- -D warnings

# Run all unit and integration tests
cargo test --workspace

# Build debug binaries (add --release for optimized build)
cargo build --workspace
```

When dependencies are already cached in Cargo's local registry, append `--offline` to any Cargo command above.

## CLI Quick Reference

All commands default to **strictly read-only** execution and run safely without Administrator privileges (reporting `AccessDenied` explicitly where Windows restricts a resource).

```powershell
# Hardware discovery & topology correlation
cargo run -- devices list
cargo run -- devices list --bus hid --json
cargo run -- devices inspect --vid 0600 --pid 036C

# Low-level USB host controllers, hubs, ports, descriptors, and endpoints
cargo run -- usb list
cargo run -- usb descriptors --vid 0600 --pid 036C
cargo run -- usb endpoints --vid 0600 --pid 036C

# HID interface listing, report descriptor parsing, and passive monitoring
cargo run -- hid list
cargo run -- hid descriptor --vid 0600 --pid 036C
cargo run -- hid monitor --vid 0600 --pid 036C --seconds 10

# Full read-only diagnostic bundle export
cargo run -- diagnostics export --vid 0600 --pid 036C --output diagnostics.json

# General-purpose protocol research & USBPcap dissection
cargo run -- research tools
cargo run -- research import-pcap --input capture.pcap --vid 0600 --pid 036C --output session.json
cargo run -- research analyze --input session.json
cargo run -- research compare --baseline idle.json --target active.json
cargo run -- research probe --vid 0600 --pid 036C --interface 4 --samples 3

# Direct WinUSB interface inspection (only when WinUSB is bound to the target interface)
cargo run -- usb winusb-probe --vid 0600 --pid 036C --mi 4 --get-report 1:BC:16 --read-pipe 82
# Note: Raw OUT pipe writes require explicit opt-in via --allow-write
```

## Core Engineering & Safety Principles

- **Evidence-Based Telemetry**: Every metric carries an explicit `DataProvenance` (`Measured`, `Estimated`, `Cached`, `Unverified`, `Unavailable`). Unavailable hardware telemetry remains `None` and is never fabricated.
- **Explicit Capability States**: Capabilities distinguish `Supported`, `Unsupported`, `AccessDenied`, and `Unknown` rather than collapsing failures into booleans.
- **Read-Only by Default**: Discovery, inspection, descriptor parsing, monitoring, and controlled probing never write to hardware. Explicit authorization (`--allow-write`) is required for raw USB OUT pipe writes.
- **No Unnecessary Privileges**: Standard inspection runs unprivileged; privileged operations are strictly scoped and documented.

## Documentation

- [AGENTS.md](AGENTS.md) — Permanent engineering, unsafe Rust, safety, and verification rules
- [docs/architecture.md](docs/architecture.md) — Verified current design and scalable general product architecture
- [docs/roadmap.md](docs/roadmap.md) — Prioritized incremental development roadmap
- [docs/security-and-privileges.md](docs/security-and-privileges.md) — Privilege boundaries, hardware safety, and capture hygiene policy
- [docs/phase2-kernel-feasibility.md](docs/phase2-kernel-feasibility.md) — Evaluation of USB Hub IOCTLs, USBPcap, WinUSB, and kernel-mode options
- [research/devices/gamepower-ultima/README.md](research/devices/gamepower-ultima/README.md) — Closed reference hardware research case study
