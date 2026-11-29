# SystemCore Security, Privilege & Hardware Safety Policy

This document defines mandatory security boundaries, Windows privilege requirements, hardware safety rules, and diagnostic data hygiene for SystemCore.

---

## 1. Privilege Classification Matrix

SystemCore follows the **Principle of Least Privilege**: every command runs as a standard (non-Administrator) Windows user unless Windows explicitly requires elevation for the targeted API.

| Operation Category | Required Privilege | Enforcement & Degradation Behavior |
|---|---|---|
| PnP enumeration (`USB`, `HID`, `Bluetooth`, `Audio`) | **Standard User** | Runs unprivileged via SetupAPI & WASAPI COM. |
| HID descriptor & `HidP_GetCaps` inspection | **Standard User** | Opens query-only handles (`dwDesiredAccess = 0`) so exclusive collections (keyboards/mice) remain inspectable without elevation. |
| Passive HID monitoring & read-only `GetInputReport` | **Standard User** | Falls back to query-only when streaming read is locked; reports `CapabilityState::AccessDenied` explicitly rather than failing silently. |
| USB Hub IOCTL topology & descriptors (`usbhub3.sys`) | **Standard User** (outside restricted app/sandbox tokens) | Reports `AccessDenied` per hub if OS policy blocks `CreateFileW` on hub device paths. |
| Offline USBPcap `.pcap` dissection & session analysis | **Standard User** | Pure-Rust parser with zero OS driver calls or external binaries. |
| Audio volume/session control, Display DDC/CI, Power plans *(planned)* | **Standard User** | Uses user-session WASAPI, DXVA2/MonitorConfig, and PowerProf APIs. |
| Live USBPcap bus sniffing (`USBPcapCMD.exe`) | **Administrator** | Required by Windows to open `\\.\USBPcapN` filter device objects. Strictly passive read-only sniffing. |
| Windows Service start/stop/config, Driver binding (e.g., temporary inbox `WinUSB`) | **Administrator + Explicit User Confirmation** | Never executed automatically by SystemCore CLI/library code. Must document rollback path prior to execution. |
| Direct EC / SMBus / MSR / Super-I/O hardware access *(future, only when justified)* | **Administrator + Signed Kernel Driver (WHQL / EV)** | Never disable Secure Boot, HVCI, or Driver Signature Enforcement automatically. |

---

## 2. Hardware Safety Rules

1. **Read-Only by Default**: Discovery, descriptor inspection, passive monitoring, and controlled probes (`research probe`) never issue HID Output writes, Feature writes, or USB OUT control/pipe writes.
2. **Explicit Write Authorization**: Any raw write path (such as `system-core usb winusb-probe --write-pipe`) is rejected unless the caller passes explicit opt-in (`--allow-write`) and has a documented, verified protocol justification.
3. **No Speculative Writes or Brute-Forcing**: Never iterate unknown report IDs for writes, never send unverified firmware/DFU commands, and never probe unknown vendor control transfers automatically.
4. **No Fabricated Telemetry**: Missing, access-denied, or unverified hardware metrics MUST remain `None` with `DataProvenance::Unavailable` or `CapabilityState::Unknown` / `AccessDenied`.
5. **Bounded I/O & Cancellation**: All hardware I/O uses overlapped handles (`FILE_FLAG_OVERLAPPED`), bounded timeouts, cooperative cancellation (`AtomicBool`), and synchronous drain (`CancelIoEx` + `GetOverlappedResult(..., true)`) before returning so kernel IRPs never outlive Rust buffers.

---

## 3. Driver Management & Rollback Policy

When temporary single-interface driver replacement (e.g., Microsoft-signed inbox `winusb.inf`) is used externally during hardware research:

- Only **Microsoft-signed inbox drivers** or vendor-signed production drivers may be bound.
- Bind only to the **single target composite interface** (e.g., `MI_03`), leaving unrelated interfaces (e.g., audio `MI_00`) untouched.
- Verify restoration to the original inbox driver (e.g., `input.inf` / `HidUsb`) and device health status immediately afterward.
- SystemCore libraries never perform silent driver swaps or registry edits.

---

## 4. Input Validation & Untrusted Binary Hygiene

All bytes originating from USB descriptors, HID report descriptors, Win32 IOCTL buffers, `.pcap` files, external tool stdout, and CLI arguments are treated as **untrusted input**:

- Enforce bounds checks, checked arithmetic (`checked_add`, `checked_mul`), and recursion/nesting limits (`MAX_STATE_STACK_DEPTH = 32`, `MAX_COLLECTION_DEPTH = 64`).
- Validate ASCII/UTF-8 character boundaries before string slicing.
- Never use `.unwrap()` or `.expect()` on fallible OS, hardware, or parsing paths in production code.
- Bound Win32 IOCTL output parsing by the kernel-reported `bytes_returned` value, not merely the allocated buffer capacity.

---

## 5. Privacy & Capture Hygiene

- **Strict Device Isolation in USBPcap**: When filtering captures by `--vid`/`--pid` or `--device-address`, if no matching device descriptor is observed in the capture, SystemCore MUST return **0 frames** rather than falling back to unfiltered bus traffic (preventing accidental capture of keyboard keystrokes or mouse input).
- **Repository Exclusion**: Raw captures (`captures/`, `*.pcap`, `*.pcapng`, `*.bin`, `*.hex`), firmware dumps (`*.ufw`), local diagnostic JSON exports (`/*.json`), and machine-specific scripts are excluded via `.gitignore` and must never be committed to Git.
- **No Secrets or Credentials**: Diagnostic exports contain hardware metadata only; future network/process/system collectors must redact tokens, environment secrets, and command-line credentials before export.
