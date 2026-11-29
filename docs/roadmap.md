# SystemCore — Prioritized Development Roadmap

This roadmap defines incremental, verifiable milestones to evolve SystemCore from its stabilized hardware discovery and USB/HID diagnostics baseline into a general-purpose Windows system management, hardware interaction, diagnostics, and automation platform.

---

## Recommended Implementation Order

```text
M0 (Complete: Stabilized Baseline)
 └─► M1: Unified Engine, Async Runtime & Live System Event Bus
      ├─► M2: Audio (Per-App WASAPI), Display (DDC/CI) & Power Control
      └─► M3: System Telemetry (CPU, GPU, Memory, Network, Processes, Services)
           └─► M4: Configuration Persistence & Rule-Based Automation Engine
                └─► M5: Tauri + React Desktop Application
                     └─► M6: Peripheral/RGB Extensions & On-Demand Privileged Helper
                          └─► M7: Signed Kernel-Assisted Sensor Integration (Only When Justified)
```

---

## Milestone Details

### M0 — Stabilized Foundation & Clean Baseline *(Completed)*

- **Scope**: 8-crate workspace (`system-core`, `system-platform-windows`, `system-discovery`, `system-transport`, `system-protocol`, `system-devices`, `system-diagnostics`, `system-cli`), overlapped HID & WinUSB transports, USB Hub IOCTL topology, pure-Rust `LINKTYPE_USBPCAP` dissector, read-only probing, closed reference device case (`GamepowerUltimaProfile`), and verified security/layering boundaries.
- **Acceptance Criteria**: All 5 Cargo verification gates pass with zero warnings; `system-diagnostics` decoupled from `system-platform-windows`; zero hardcoded vendor branches in generic infrastructure; clean local Git baseline.

---

### M1 — Unified Engine Facade & Live System Event Bus

- **Scope**:
  - Introduce `system-engine` (`SystemCoreEngine`) owning `DeviceRegistry`, discovery providers, `CommandDispatcher`, and device lifecycle state.
  - Add Windows PnP hotplug notifications (`CM_Register_Notification`) and power/session event listeners in `system-platform-windows::events`.
  - Introduce cooperative `Ctrl+C` cancellation propagation in `system-cli` and structured `SystemEvent` streaming.
  - Add trait-based `DiscoveryRegistry` and `DeviceLifecycleState` handling (clean handle teardown on unplug).
- **Dependencies**: M0.
- **Key Risks**: Threading/COM apartment mismatches between Win32 notification callbacks and Rust channels; callback re-entrancy during rapid USB hotplug.
- **Privilege Impact**: Standard User (non-admin).
- **Acceptance Criteria**:
  - `system-cli` routes commands through `system-engine` without changing existing CLI contracts.
  - Live USB/HID plug/unplug events emit `DeviceArrived`/`DeviceRemoved` within < 500 ms with zero handle leaks.
  - Automated tests verify event ordering, cancellation propagation, and lifecycle state transitions using mock providers.

---

### M2 — Audio, Display & Power Management (`system-control`)

- **Scope**:
  - Create `system-control` crate implementing policy-checked mutating commands with dry-run and before/after state reporting.
  - **Audio**: Master endpoint volume/mute, default playback/capture endpoint switching, and per-application audio session volume/mute via WASAPI `IAudioSessionManager2`.
  - **Display**: Monitor enumeration (DXGI / DisplayConfig), brightness/contrast/input-source control via DDC/CI (`dxva2`), and display topology inspection.
  - **Power**: Active Windows power scheme inspection/switching (`PowerProf`), battery/AC power status telemetry (`GetSystemPowerStatus`).
  - Expose CLI commands (`audio`, `display`, `power`) with `--json` and `--dry-run`.
- **Dependencies**: M1 (`CommandDispatcher`, `SystemEvent`).
- **Key Risks**: DDC/CI monitor firmware quirks (monitors that silently drop or take 50–100 ms per VCP command); undocumented `IPolicyConfig` COM interface stability across Windows 11 updates (must isolate and degrade gracefully to `Unsupported`).
- **Privilege Impact**: Standard User (user-session APIs).
- **Acceptance Criteria**:
  - All controls report explicit `Supported` / `Unsupported` / `AccessDenied` capability states (e.g., monitors without DDC/CI report `Unsupported`, never fake success).
  - Unit tests cover command validation, policy gates, dry-run mode, and mock providers; live verification confirms non-admin operation on Windows 11.

---

### M3 — System Telemetry, Network, Processes & Services (`system-telemetry`)

- **Scope**:
  - Create `system-telemetry` crate with bounded polling, rate limiting, and explicit `DataProvenance` tagging.
  - **CPU & Memory**: Per-core/total utilization, frequency/load, physical/commit RAM usage via native Win32/PDH APIs.
  - **GPU**: Adapter inventory, VRAM usage, and engine utilization via DXGI / D3DKMT (with optional vendor library bindings behind feature flags; missing sensors stay `Unavailable`).
  - **Network**: Interface enumeration, link speed, IPv4/IPv6 addresses, byte/packet counters, and connectivity diagnostics via IP Helper API.
  - **Processes & Services**: Read-only process inventory (PID, image path, CPU/memory, parent PID) and Windows Service status enumeration via `SC_MANAGER_ENUMERATE_SERVICE`.
  - **Bluetooth**: Enhanced paired/connected state, RSSI/battery telemetry where exposed by Windows PnP/WinRT GATT (`0x180F`).
  - Expose CLI commands (`telemetry`, `network`, `processes`, `services`) and integrate into `diagnostics export` with secret redaction.
- **Dependencies**: M1.
- **Key Risks**: Polling overhead causing measurable CPU usage; WMI/PDH localization bugs on non-English Windows installs (prefer English invariant PDH paths `PdhAddEnglishCounterW` or direct Win32 structs over localized names!).
- **Privilege Impact**: Standard User for read-only inspection (protected/system process details explicitly report `AccessDenied` rather than failing the whole snapshot).
- **Acceptance Criteria**:
  - Telemetry snapshot completes in < 250 ms with < 1% steady-state CPU overhead.
  - Verified on non-English Windows locale (e.g., Turkish Windows 11) with zero locale-dependent counter parse failures.
  - Redaction unit tests confirm sensitive command-line flags/tokens are stripped from diagnostic exports.

---

### M4 — Configuration Persistence & Rule-Based Automation (`system-automation`)

- **Scope**:
  - Versioned TOML/JSON configuration store under `%APPDATA%\SystemCore\` with atomic file writes and schema migration.
  - Create `system-automation` crate implementing `Trigger -> Condition -> Action` rules (e.g., *"When USB headset X connects -> switch default audio output and set app Y volume to 60%"*, *"When AC power disconnects -> switch to Balanced power plan and dim DDC/CI monitor to 50%"*).
  - Safety mechanisms: loop/oscillation prevention (cooldown + max executions per minute), explicit dry-run simulator, per-rule enable/disable, and structured execution history.
  - CLI commands (`rules list/validate/test/run`).
- **Dependencies**: M1 (events), M2 (actions), M3 (conditions/telemetry).
- **Key Risks**: Feedback loops between triggers and actions (e.g., audio change triggering another audio rule); corrupted config files on abrupt shutdown.
- **Privilege Impact**: Standard User (rules cannot silently escalate privileges; privileged actions are blocked unless explicitly authorized).
- **Acceptance Criteria**:
  - Rule engine achieves > 90% deterministic unit-test coverage covering trigger matching, cooldowns, loop prevention, and schema migration.
  - Atomic persistence tests verify config integrity on write errors.

---

### M5 — Desktop Application (`apps/desktop` — Tauri + React)

- **Scope**:
  - Build a clean Tauri v2 + React + TypeScript desktop application embedding `system-engine` directly in the Rust backend.
  - Core views: Hardware & USB/HID Explorer, Live System Telemetry Dashboard, Audio & Per-App Mixer, Display & Power Controls, Automation Rule Builder, and Diagnostics Export.
  - UI strictly displays `DataProvenance` and `CapabilityState` badges (`Measured`, `Unavailable`, `AccessDenied`, `Unknown`)—never displaying fake zeros or fabricated percentages.
  - Optional system-tray mode for background event-driven automation.
- **Dependencies**: M1–M4.
- **Key Risks**: IPC serialization bottlenecks if high-frequency telemetry floods WebView; frontend state desync after device hotplug.
- **Privilege Impact**: Standard User.
- **Acceptance Criteria**:
  - Zero business or Win32 logic in TypeScript; all state mutations go through `CommandDispatcher`.
  - Cold startup < 1.5 s; idle tray memory footprint bounded; live hotplug updates UI cleanly without manual refresh.

---

### M6 — Peripheral/RGB Extensions & On-Demand Privileged Helper

- **Scope**:
  - Expand `system-devices` with additional verified, documented peripheral profiles (e.g., standard HID Battery Usage Page `0x84`/`0x85` devices, verified gaming peripherals/RGB controllers with evidence-backed protocols).
  - Add an optional, strictly scoped **on-demand elevated helper** (`system-helper`) invoked via UAC *only* for explicit user-confirmed Admin operations (e.g., Windows Service start/stop/restart, live USBPcap capture orchestration).
  - Evaluate whether continuous unattended privileged automation justifies introducing an ACL-hardened Windows Service (see `docs/architecture.md` §4).
- **Dependencies**: M2–M5.
- **Key Risks**: Peripheral firmware bugs if unverified HID writes are sent; privilege escalation vulnerabilities if IPC/arguments to an elevated helper are insufficiently validated.
- **Privilege Impact**: Standard User default; explicit UAC elevation per privileged operation.
- **Acceptance Criteria**:
  - Every new device profile includes a documented research/protocol evidence record under `research/devices/` and deterministic mock-transport tests.
  - Elevated helper validates strict allowlisted command schemas and writes an audit log for every privileged action.

---

### M7 — Kernel-Assisted Hardware Sensor Integration *(Conditional / Only When Justified)*

- **Scope**:
  - Target hardware telemetry that genuinely has **no** user-mode Windows API (motherboard Embedded Controller fan curves, SMBus/I2C DIMM/VRM sensors, Super-I/O chips, CPU MSRs).
  - Implement `IoctlTransport` in `system-transport` talking strictly to a **properly signed, minimal, read-only-first KMDF driver** (or vetted Microsoft/WHQL-signed driver interface—never shipping vulnerable legacy unsigned/blocklisted drivers such as `WinRing0`).
- **Dependencies**: M3, M6, EV code-signing / WHQL attestation pipeline, and documented security threat model.
- **Key Risks**: Kernel stability (BSOD), HVCI / Core Isolation / Vulnerable Driver Blocklist compliance, and ongoing driver signing/maintenance cost.
- **Privilege Impact**: Administrator + WHQL-signed Kernel Driver.
- **Acceptance Criteria**:
  - Driver passes HLK / Driver Verifier / HVCI compatibility checks without disabling Secure Boot or DSE.
  - Strict ACLs restrict device interface access; invalid IOCTL buffers fail safely without kernel panics.
