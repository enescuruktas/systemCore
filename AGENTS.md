# SystemCore Workspace Rules

This file defines mandatory permanent engineering, safety, and architectural rules for SystemCore.

## 1. Architectural Boundaries

- Maintain strict separation across layers:
  - `system-core`: Pure domain models, capability system, error types, and trait abstractions. No Windows API calls, no transport I/O, no vendor-specific logic.
  - `system-platform-windows`: Native Win32/COM/SetupAPI/CfgMgr32/HID/Core Audio bindings and RAII wrappers. No vendor device logic or CLI formatting.
  - `system-discovery`: Hardware enumeration, topology correlation, and identity normalization using platform/core abstractions. No vendor protocol details.
  - `system-transport`: Communication channel implementations (Win32 overlapped HID, HIDAPI, mock transports). No vendor device policies.
  - `system-protocol`: Wire-format codecs, HID report descriptor parser, packet framing, and report validation. No OS handles or vendor profiles.
  - `system-devices`: Device and vendor profiles implementing core traits via a registry. Adding a new device MUST NOT require modifying existing device implementations or core infrastructure.
  - `system-diagnostics`: Structured logging, packet capture, read-only probing, and JSON diagnostics export. Must access platform capabilities through `system-discovery` and `system-transport`, never directly importing `system-platform-windows`.
  - `system-cli`: Argument parsing and user-facing output only. Keep all engine logic in library crates so future GUI frontends (e.g., Tauri + React) can reuse the exact same APIs.
- Never leak vendor-specific quirks, magic bytes, hardcoded profile branches, or device workarounds into `system-core`, `system-discovery`, `system-transport`, `system-diagnostics`, `system-cli`, or `system-platform-windows`.

## 2. Rust Coding Standards

- Follow Rust Edition 2024 idioms, `rustfmt`, and zero-warning `clippy` (`cargo clippy --workspace --all-targets -- -D warnings`).
- Use structured error handling with `thiserror` in library crates; never use `.unwrap()` or `.expect()` on fallible hardware, OS, or untrusted input paths in production code.
- Distinguish `Unsupported`, `AccessDenied`, and `Unknown` capability states explicitly; never collapse them into a boolean or generic failure.
- Distinguish `Measured`, `Estimated`, `Cached`, `Unverified`, and `Unavailable` data provenance explicitly. Never fabricate default, placeholder, or estimated battery percentages or telemetry values.
- Never create empty stub modules, fake implementations, or unused dependencies.

## 3. Unsafe Rust Discipline

- Use `unsafe` ONLY where technically required (FFI calls to Windows APIs or C libraries).
- Isolate all `unsafe` code inside small, audited wrapper functions or RAII types in `system-platform-windows` (or FFI boundaries in `system-transport`).
- Every `unsafe` block MUST have a `// SAFETY:` comment explaining the upheld invariants (pointer validity, buffer lengths, alignment, lifetime, handle ownership).
- Manage all native handles (`HANDLE`, `HDEVINFO`, `PHIDP_PREPARSED_DATA`, COM apartments) with RAII `Drop` guards so resources are released on every return and error path.

## 4. Native Windows API Access

- Perform hardware I/O with explicit timeouts, cancellation support, and clean disconnect handling; never block indefinitely on synchronous device reads.
- Prefer overlapped I/O (`FILE_FLAG_OVERLAPPED` + `WaitForSingleObject` + `CancelIoEx`) for Win32 HID reads.
- Distinguish Windows-reconstructed HID descriptors (HIDAPI / `HidP_GetCaps`) from raw USB wire descriptors (`IOCTL_USB_GET_DESCRIPTOR_FROM_NODE_CONNECTION` / WinUSB).
- Do not interpret Windows zero-padding, cached buffers, or Report ID prefix bytes as genuine device telemetry.
- Request Administrator privileges only when strictly necessary and document why.

## 5. Hardware Safety

- Default to strictly read-only inspection and passive monitoring for unknown or unverified devices.
- NEVER automatically send unverified firmware commands, arbitrary register writes, vendor feature writes, or destructive control transfers.
- Require explicit user confirmation before any persistent hardware change, firmware flash, driver replacement, or OS security setting modification.
- Clearly document required permissions and operational risks before executing privileged or mutating hardware operations.

## 6. Protocol Reverse Engineering & Evidence-Based Research

- Separate verified observations from hypotheses in all research documentation under `research/devices/`.
- Treat all bytes received from hardware and vendor drivers as untrusted input; validate bounds, lengths, and report IDs defensively.
- Record failed experiments (exact command/report, target interface, observed response, date) so unsuccessful probes are not blindly repeated.
- Never present speculated protocol fields or mock-test results as verified real-hardware behavior.

## 7. Mandatory Testing & Verification

- Every change MUST pass:
  - `cargo fmt --all -- --check`
  - `cargo check --workspace --all-targets`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
  - `cargo build --workspace`
- Include unit tests for parsers (including malformed/truncated inputs), capability logic, error/timeout handling, mock transport behavior, and CLI argument validation.
- Never report a command or hardware test as passed unless it was actually executed and verified.

## 8. Dual Rust Workspaces, Application Boundary & Release Hygiene

- **Dual Rust Targets**: `apps/aula-desktop/src-tauri` is excluded from the root Cargo workspace and maintains its own `Cargo.toml` and `Cargo.lock`. Verification gates (`cargo check`, `cargo clippy -- -D warnings`) apply to both the root workspace and `apps/aula-desktop/src-tauri`.
- **Shared Application Layer**: `system-app` is the single composition root for end-user product flows (Tauri desktop and `system-core app` CLI). Never bypass `CommandPolicyGate` or duplicate capability/authorization logic in UI or IPC layers.
- **Privacy Scan Before Sharing or Release**: Run `scripts/scan-privacy.ps1` before committing research logs, exporting diagnostics, or distributing binaries. Never embed personal user paths, MAC addresses, serial numbers, or container IDs.
- **No Automatic Live Hardware Execution**: Ignored live hardware tests (e.g. `#[ignore]` tests in `system-device-aula`) and hardware-mutating commands MUST NEVER be executed automatically without explicit user confirmation.
- **Evidence Levels**: Strictly separate `Unknown`, `Candidate`, `Matched`, and `Verified`. A catalog match never authorizes hardware writes on its own.
