# SystemCore

SystemCore is an extensible, vendor-independent Windows hardware intelligence and system control platform written in Rust.

## Workspace Layout

- `crates/system-core`: Domain models, capability system, data provenance types, error hierarchy, and core traits.
- `crates/system-platform-windows`: Isolated native Windows API layer (SetupAPI, CfgMgr32, Win32 HID overlapped I/O, Core Audio WASAPI, Bluetooth PnP metadata) with RAII resource management.
- `crates/system-discovery`: Real-time hardware enumeration, VID/PID normalization, and device topology correlation.
- `crates/system-transport`: Hardware transport implementations (native Win32 overlapped HID, HIDAPI descriptor transport, and deterministic mock transport).
- `crates/system-protocol`: USB HID 1.11 report descriptor parser, packet framing, report length/ID validation, and Windows padding analysis.
- `crates/system-devices`: Extensible device profile registry and device-specific intelligence (starting with Gamepower ULTIMA Wireless).
- `crates/system-diagnostics`: Structured `tracing` setup, read-only HID diagnostics, passive monitoring, and JSON export.
- `crates/system-cli`: `system-core` command-line interface for discovery, inspection, monitoring, and diagnostics export.
- `docs/`: Architecture documentation and Phase 2+ extension plans.
- `research/devices/`: Persistent, evidence-based hardware research logs.

## CLI Quick Reference

```powershell
cargo run -- devices list
cargo run -- devices list --json
cargo run -- devices inspect --vid 0600 --pid 036C
cargo run -- hid list
cargo run -- hid descriptor --vid 0600 --pid 036C
cargo run -- hid monitor --vid 0600 --pid 036C --seconds 10
cargo run -- diagnostics export --vid 0600 --pid 036C
```

## Verification Commands

```powershell
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace
```
