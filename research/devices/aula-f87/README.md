# AULA F87 / F87 Pro — Hardware & Protocol Research Log

> **Status**: Active — Live Hardware Validation & Standalone Desktop Control Verified (`2026-12-13`)
> **Policy**: Verified Facts, Community-Reported Hypotheses, and Hardware Uncertainties are strictly separated. Zero speculative writes, firmware commands, or bootloader operations are ever executed automatically.

---

## 0. License & Clean-Room Reference Audit

SystemCore is dual-licensed under `MIT OR Apache-2.0`. Before referencing any external repository, licenses and accessibility were audited:

| Source | URL | License | Clean-Room / Code Policy |
|---|---|---|---|
| `meursault03/aula-f87pro-linux` | <https://github.com/meursault03/aula-f87pro-linux> | **MIT** | Compatible; 240-byte `f87pro-control-descriptor.bin` matches our live `258A:010C` wire descriptor 240/240 bytes. Cross-verified `0x82`, `0x84`, `0x83`, `0x85` macro framing, debounce (`0x03`), and sleep (`0x18`). |
| `Roserrosie/f87pro-web-driver` | <https://github.com/Roserrosie/f87pro-web-driver> | **MIT** | Compatible; independent WebHID F87 Pro implementation cross-verifying `0x82`/`0x84`/`0x04`/`0x8A`/`0x0A`/`0x83`/`0x03`, `5A A5` signatures, factory dumps, and safety invariants. |
| `Dahuum/aula-studio` | <https://github.com/Dahuum/aula-studio> | **MIT** | Compatible; `CDevG5KB`/`OemDrv.exe` static analysis documenting `0x86`/`0x06` (`384B` / `378B` planar 126-slot R/G/B + 6B tail) and confirming multi-bank `F87` family limits. |
| `bakiakyol/aula-f75-hub` | <https://github.com/bakiakyol/aula-f75-hub> | **MIT** | Compatible; cross-verified `0x84` side light offsets (`0x12..=0x15` = mode/color/brightness/speed), planar `0x86`/`0x06`, fixed-header volatile `0x08` real-time frames, and permanently forbidden dump opcodes (`0x88/0x8B/0x8E/0x91`). |
| `whiskey00/lumen75` | <https://github.com/whiskey00/lumen75> | **MIT** | Compatible; corroborated wired `0x06` framing, `0x86`/`0x06` planar table, and hardcoded `0x08` volatile real-time RGB frame (`[06 08 00 00 01 00 7A 01]`). |
| `vndarkblue/aula-keybind` | <https://github.com/vndarkblue/aula-keybind> | **MIT** | Compatible conceptually (F75/F87 keybind notes); hardware differences verified locally. |
| `marcoslor/Aula-F87-Controller` | <https://github.com/marcoslor/Aula-F87-Controller> | **No License (All Rights Reserved)** | **DO NOT COPY CODE.** Used solely as high-level community hypothesis reference subject to local verification. |
| `veysiemrah/aula-rgb-controller` | <https://github.com/veysiemrah/aula-rgb-controller> | **GPL-3.0** | **DO NOT COPY OR PORT CODE.** Incompatible with `MIT OR Apache-2.0`. |
| `leetrat/aula-f87-rgb` | <https://github.com/leetrat/aula-f87-rgb> | **Inaccessible / Unverified** | Excluded; no protocol claims derived from this source. |

---

## 1. Verified Hardware Identity & USB Topology (`2026-12-13`, Read-Only)

Observed on Windows 11 x64 without Administrator privileges via `system-core.exe` read-only commands (`devices inspect`, `usb list`, `usb descriptors`, `usb endpoints`, `hid descriptor`, `devices list --bus bluetooth`, `research probe`).

### 1.1 Connected Candidate Device (`258A:010C`)

| Property | Verified Observation | Source |
|---|---|---|
| Connection Mode | **USB Wired** (Full Speed, 12 Mbps; USB 1.1/2.0) | `system-core usb list` |
| USB VID / PID / Rev | `0x258A` / `0x010C` / `bcdDevice = 0x0100` (`bcdUSB = 0x0200`) | `IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX` |
| Strings | `Manufacturer = "BY Tech"`, `Product = "Gaming Keyboard"`, `Serial = None` | Live USB String Descriptors |
| Hub / Port / Address | `USB\ROOT_HUB30\SYNTHETIC_HUB_0` -> `USB\VID_174C&PID_2074\SYNTHETIC_HUB_1` *(synthetic)* | `system-core usb list` |
| Composite Container ID | `{00000000-0000-4000-8000-00000000F870}` *(synthetic)* | SetupAPI `DEVPKEY_Device_ContainerId` |
| Power / EP0 | `MaxPower = 500 mA`, `EP0 MaxPacket = 8 B`, `NumCfgs = 1`, `wTotalLength = 59 B` | USB Configuration Descriptor |
| 2.4 GHz Receiver (`3554:FA09`) | **Not connected** *(Note: `3554:F58A` on Port 4 is `VXE NordicMouse 1K Dongle`, unrelated mouse)* | `system-core usb list` |
| Bluetooth Mode | **0 Bluetooth nodes present** | `system-core devices list --bus bluetooth` |

### 1.2 Verified USB Interfaces & Endpoints

| Interface | Class / SubClass / Proto | Wire HID Descriptor Len | Endpoints | Architectural Implication |
|---|---|---:|---|---|
| **IF 0 (`MI_00`)** | `0x03` (HID) / `0x01` (Boot) / `0x01` (Keyboard) | **67 B** (HIDAPI: 66 B) | `EP 0x81 IN` Interrupt, `MaxPacket = 8 B`, `Interval = 1 ms` (`1000 Hz`) | Standard 6KRO keyboard + LED Output (`2 B`). |
| **IF 1 (`MI_01`)** | `0x03` (HID) / `0x00` / `0x00` | **240 B** (7 Top-Level Collections) | `EP 0x82 IN` Interrupt, `MaxPacket = 16 B`, `Interval = 1 ms` (`1000 Hz`) | **No Interrupt OUT endpoint.** All host-to-device vendor writes use EP0 Control Transfers (`HidD_SetFeature`). |

### 1.3 Windows Multi-Collection HID Layout (`MI_00` + `MI_01&COL01..COL07`)

| Collection | Driver / Service | Usage Page : Usage | Report IDs | In (B) | Out (B) | Feat (B) | Observed Role |
|---|---|---|---|---:|---:|---:|---|
| `MI_00` | `kbdhid` | `0x0001:0x0006` | `0x00` (implicit) | 9 | 2 | 0 | Boot Keyboard |
| `MI_01&COL01` | HID System | `0x0001:0x0080` | `0x01` | 2 | 0 | 0 | System Power/Sleep |
| `MI_01&COL02` | HID Consumer | `0x000C:0x0001` | `0x02` | 3 | 0 | 0 | Consumer Control |
| `MI_01&COL03` | Vendor HID | **`0xFF00:0x0001`** | `0x03` | 4 | 0 | 0 | Vendor Input (3B payload, Usage `0x2F`) |
| `MI_01&COL04` | `kbdhid` | `0x0001:0x0006` | `0x04` | 16 | 0 | 0 | NKRO Bitmap (120 bits) |
| **`MI_01&COL05`** | **Vendor HID** | **`0xFF00:0x0001`** | **`0x05`** | **0** | **0** | **6** | **Vendor Command Feature Channel (5B payload + 1B ID)** |
| **`MI_01&COL06`** | **Vendor HID** | **`0xFF00:0x0001`** | **`0x06`** | **8** | **0** | **520** | **Vendor Data Feature Channel (519B payload + 1B ID, 7B Input)** |
| `MI_01&COL07` | `mouhid` | `0x0001:0x0002` | `0x07` | 8 | 0 | 0 | Virtual Mouse (macros/remap) |

**Critical Disambiguation Rule:** `COL03`, `COL05`, and `COL06` share identical `UsagePage = 0xFF00` and `Usage = 0x0001`. Software MUST select channels using `MI_01` + `UsagePage == 0xFF00` + `FeatureReportByteLength` (`6` vs `520`) + `ReportID` (`0x05` vs `0x06`), never by `UsagePage`/`Usage` alone.

### 1.4 Read-Only Controlled Probe Results (`2026-12-13`, Zero Writes Issued)

Executed `system-core research probe --vid 258A --pid 010C --interface 1 --samples 1`:

| Interface / Report | Operation | Observed Result | Verified Meaning |
|---|---|---|---|
| `COL01` (`0x01`, 2B) | `HidD_GetInputReport` | STALL (`Win32 error 31 / ERROR_GEN_FAILURE`) | Does not support synchronous EP0 `GET_REPORT(Input)`. |
| `COL02` (`0x02`, 3B) | `HidD_GetInputReport` | STALL (`Win32 error 31`) | Does not support EP0 `GET_REPORT(Input)`. |
| `COL03` (`0x03`, 4B) | `HidD_GetInputReport` | STALL (`Win32 error 31`) | Does not support EP0 `GET_REPORT(Input)`. |
| `COL04` (`0x04`, 16B) | `HidD_GetInputReport` | `Win32 error 1` (`ERROR_INVALID_FUNCTION`) | `kbdhid` NKRO collection rejects `GetInputReport`. |
| **`COL05` (`0x05`, 6B)** | `HidD_GetFeature` | **STALL (`Win32 error 31`)** | Unprimed `GetFeature(0x05)` is rejected by firmware. |
| **`COL06` (`0x06`, 520B)** | `HidD_GetFeature` | **Succeeded in 16 ms (non-admin)** -> `520` bytes of `0x00` | Windows `HidD_GetFeature` works without Admin on `COL06`; unprimed buffer returns all zeros (`0x00` * 520). |
| `COL06` (`0x06`, 8B) | `HidD_GetInputReport` | STALL (`Win32 error 31`) | Vendor input uses interrupt pipe `EP 0x82` or requires primed command. |
| `COL07` (`0x07`, 8B) | `HidD_GetInputReport` | `Win32 error 1` | `mouhid` rejects `GetInputReport`. |

---

## 2. Cross-Verified AULA F87 Pro Wired Protocol (`258A:010C`, `MI_01&COL06`, `0x06`, 520B)

> **Wire Descriptor Proof (`2026-12-13`):** The 240-byte `IF 1 (MI_01)` wire HID report descriptor captured from our live `258A:010C` unit (`research/devices/aula-f87/fixtures/wired_258a_010c_descriptors.json`) matches `meursault03/aula-f87pro-linux/tests/fixtures/f87pro-control-descriptor.bin` **240/240 bytes identically**. Physical model is confirmed as **AULA F87 Pro**; `USBPcap3` targets the active root hub (`Port 10 -> Downstream Hub Port 2`, `ADDR = 6`).

### 2.1 Verified Command Set & Framing (`Report ID 0x06`, 520 Bytes)

Frame header (`8` bytes + up to `512` bytes payload, zero-padded to `520` bytes; **no additive byte-519 checksum**):
`[0x06, cmd, sub, 0x00, total_packets, packet_index, len_lo, len_hi, payload...]`

| Read | Write | Purpose | `sub` | Payload Len | Signature / Safety Invariant |
|---|---|---|---:|---:|---|
| `0x82` | — | Hardware Identity Fingerprint | `1` | `6` | F87 Pro = `[03, 00, 00, 00, 01, 0B]` or live-verified `[03, 00, 00, 00, 03, 66]`; F87 = `[03, 00, 00, 00, 00, 8F]`. Writes refused unless F87 Pro fingerprint matches. |
| `0x84` | `0x04` | LED, Side Strip & Global Settings Block | `0` | `128` | `5A A5` at `0x7E..=0x7F`; allowlisted RMW offsets: `0x03` (debounce `0..=4`), `0x09` (`0` or `1` custom), `0x0A` (effect `0..=17`, `21` custom; `LedMask=0x22120` hides `6,9,14,18`), `0x12..=0x15` (side mode/color/brightness/speed), `0x18` (sleep `minutes*2` for `0,1..5,10,15,20`), `0x3A..=0x5D` (per-effect brightness `0..=4` + `(speed << 4) \| color_idx`). |
| `0x8A` | `0x0A` | 7-Color Palette Table | `0` | `512` | `5A A5` at `0x1FA..=0x1FB`; segments `1..=13` (`offset = 21*seg + 3*slot`, `slot 0..=6`) hold `[R, G, B]` triplets. |
| `0x86` | `0x06` | Planar Per-Key RGB Matrix *(Live-verified `384B`)* | `0` | `384` / `378` | Planar `126 R + 126 G + 126 B` (+ `6B` preserved tail `FF 00 00 00 00 00`); activated via `leds[0x09]=1, leds[0x0A]=21`. Only 87 valid TKL slots allowed; unrelated wired command (NOT wireless `0x13` reset). |
| — | `0x08` | Volatile Real-Time RGB Stream *(Live-verified non-mutating)* | `0` | `374` | Hardcoded header `[06 08 00 00 01 00 7A 01]` (`WIRED_LIVE_MAX_KEYS=122`, RGB triplets at `8 + 3*slot`). Zero flash persistence; verified non-mutating across `0x84`/`0x8A`/`0x83`/`0x86`. Never generalize opcode `0x08`. |
| `0x83` | `0x03` | Keymap Matrix Layer | `0..=3` | `512` | `00 00 5A A5` at slot `127` (`508..512`); 87 verified hardware key slots (`0..=101`), slot `59` (`FN`) permanently protected. |
| `0x85` | `0x05` | Onboard Macro Table | `0` | `4096` (`8x512B`) | Directory of `(offset_le16, len_le16)` pairs + UTF-16LE name + 4-byte paired key down/up events (`20-bit delay_ms`). |

**Permanently Blocked:** Factory reset (`0x11`), firmware-code dump opcodes (`0x88`, `0x8B`, `0x8E`, `0x91`), and bootloader/ISP/DFU opcodes (`0xF0..=0xFF`). Generic `0x08` frames are rejected outside `build_volatile_realtime_frame`.

### 2.2 Remaining Capabilities Status & Honest Hardware Limits

- **Live-Verified on `[03 00 00 00 03 66]` and Independently Enabled (under `0x82` F87Pro gate):**
  - `DebounceConfig` (`0x84`/`0x04` `0x03`, live value observed `0x01` = Stage 2)
  - `SleepTimer` (`0x84`/`0x04` `0x18`, live value observed `0x08` = 4 min)
  - `KeyRemapping` (Base layer `0x83`/`0x03` sub=0, slot protection on `Fn=59`) & `FnLayerRemap` (Fn1 layer `0x83`/`0x03` sub=1)
  - `Macros` (`0x85`/`0x05` 8x512B = 4096B UTF-16LE, verified readback `Ok(0)` + upload + 4096B restore)
  - `SideLighting` (`0x84`/`0x04` `0x12..=0x15` — live `0x84` shows `mode=0x04 color=0x06 bright=0x00 speed=0x02`)
  - `PerKeyRgb` (`0x86`/`0x06` planar `384B` with preserved tail `[FF 00 00 00 00 00]` + custom mode `[0x09]=1, [0x0A]=21`)
  - `MusicReactiveLighting` (WASAPI render loopback -> volatile `0x08` ~15 FPS stream) & `TelemetryReactiveLighting` (`GetSystemTimes` CPU bar -> volatile `0x08` ~15 FPS stream; note: firmware `0x08` does not send a readback ACK, so only host frame acceptance and flash non-mutation are asserted)
- **Genuinely `Unsupported` on Wired F87 Pro (`258A:010C`, confirmed from MIT `OemDrv.exe`/`CDevG5KB` analysis):**
  - `HardwareProfiles`: Firmware exposes only a single onboard configuration bank (multi-profile workflows use `LocalProfiles` JSON storage).
  - `PowerManagement`: 128B config block contains no independent LED-only idle timer register (only `SleepTimer` at `0x18`).
  - `BatteryRead`: Wired `258A:010C` exposes no HID battery percentage or charging status report (battery telemetry requires `3554:FA09` 2.4 GHz or Bluetooth GATT).
  - `FirmwareRead`: Only USB `bcdDevice` (`0x0100`) and the 6-byte `0x82` model fingerprint (`[03 00 00 00 03 66]`) are exposed safely; no human-readable firmware version string command exists (`0x88/0x8B/0x8E/0x91` return raw firmware code and remain permanently blocked).
- **Fixed Hardware Limits / Offline Modes:**
  - `PollingRateWrite` remains `Unsupported` (`1000 Hz` fixed).
  - 2.4 GHz (`3554:FA09`) & Bluetooth remain disconnected/unverified locally.

#### Executed Reversible Validation Matrix (`2026-12-13`, All Passed)

| Capability | Pre-Check | Reversible Test Write | Verification & Restore |
|---|---|---|---|
| `DebounceConfig` | `0x84` read (`0x03`) | `SetDebounce(3)` | Readback `0x84[0x03]` matched, restored baseline `init_led` (`PASS`) |
| `SleepTimer` | `0x84` read (`0x18`) | `SetSleepTimer(5)` | Readback `0x84[0x18]` matched, restored baseline `init_led` (`PASS`) |
| `KeyRemapping` | `0x83(0)` read | `pause` (slot 96) -> `F13 (0x68)` | Readback `[00 00 00 68]`, restored `layer0`, re-read `init_l0` (`PASS`) |
| `FnLayerRemap` | `0x83(1)` read | `Fn+pause` (slot 96) -> `Consumer 0x00CD` | Readback `[02 00 00 CD]`, restored `layer1`, re-read `init_l1` (`PASS`) |
| `Macros` | `0x85` 8-chunk read | `"VerifyTest"` (`F13` down/20ms/up) | Parse & readback `0x85`, restored 4096B `macros`, re-read `init_macros` (`PASS`) |
| `SideLighting` | `0x84` (`0x12..=0x15`) | `Static`, bri=2, spd=1, Red | Readback `0x84[0x12..=0x15]`, restored baseline `init_led` (`PASS`) |
| `PerKeyRgb` | `0x86` (`384B`) read | `esc`=Red, `a`=Green, `space`=Blue (`0x06`+`0x04`) | Readback `0x86` & `0x84[0x09..=0x0A]`, restored `perkey`+`led` (`PASS`) |
| Volatile `0x08` Stream | Baseline match | 5x `PreviewPerKey` fixed-header frames (`200ms` apart) | Waited `500ms`, verified `0x84`/`0x8A`/`0x83`/`0x86` 100% unchanged (`PASS`) |

---

## 3. Live Hardware Verification Results (`2026-12-13`, `258A:010C`)

Executed via `system-device-aula` integration tests (`live_f87pro_readonly_block_inspection`, `live_f87pro_controlled_rgb_verification`, `live_f87pro_readonly_extended_inspection`, & `live_f87pro_remaining_capabilities_reversible_validation`) against the connected AULA F87 Pro:

1. **Live Read-Only Block Inspection (`0x82` / `0x84` / `0x8A` / `0x83` / `0x85` / `0x86`):**
   - `0x82` Identity Fingerprint: **`[03 00 00 00 03 66]`** (added as `F87PRO_ALT_IDENTITY_FINGERPRINT`).
   - `0x84` LED Block (`128 B`): `sig_ok=true` (`5A A5` at `0x7E..=0x7F`), `debounce=2` (`0x01`), `effect=Static (0x01)`, `brightness=4`, `speed=4`, `color_index=5` (`(0, 255, 255)`), `side_mode=Neon (0x04)`, `side_color=0x06`, `side_bright=0`, `side_speed=2`, `sleep=4 min` (`0x08`).
   - `0x8A` Palette (`512 B`): `sig_ok=true` (`5A A5` at `0x1FA..=0x1FB`).
   - `0x83` Keymap Layers 0 & 1 (`512 B` each): `sig_ok=true` (`00 00 5A A5` at slot 127), Layer 0 `esc=[00 00 00 29]`, `a=[00 00 00 04]`, `space=[00 00 00 2C]`, `fn=[0D 00 00 00]`; Layer 1 `esc=[07 00 00 04]`.
   - `0x86` Per-Key Block (`384 B`): `tail=[FF 00 00 00 00 00]`.
   - `0x85` Macro Table (`4096 B`, 8 chunks): `parse_result=Ok(0)`.
2. **Genuine Hardware Backups & Reversible Test Restorations:**
   - Initial RGB backup: `hw_backup_synthetic_rgb_baseline` (`LIVE_F87PRO_VERIFICATION_OK`).
   - Remaining-capabilities baseline backup: `hw_backup_live_suite_baseline` (`%APPDATA%\SystemCore\aula\backups\hw_backup_baseline.json`).
   - Extended suite output (`92.50s`): `LIVE_REMAINING_CAPS_SUMMARY: debounce=PASS sleep=PASS keymap_base=PASS keymap_fn=PASS macros=PASS side=PASS perkey=PASS volatile_0x08_non_mutating=PASS`.
   - Every flash write passed byte-for-byte post-write readback and full byte-for-byte restoration of `0x84`, `0x8A`, `0x83(0)`, `0x83(1)`, `0x85`, and `0x86`.
3. **Production Capability Scope (`StrictHardwareVerified`):**
   - **Enabled independently after `0x82` F87 Pro verification (`13` hardware-verified capabilities):** `HardwareIdentity`, `RgbEffects`, `LightingParameters`, `PerKeyRgb`, `SideLighting`, `KeyRemapping`, `FnLayerRemap`, `Macros`, `DebounceConfig`, `SleepTimer`, `VerifiedHardwareBackup`, `MusicReactiveLighting`, `TelemetryReactiveLighting` (plus `DeviceDiscovery`, `PollingRateRead`, and `SoftwareCapability` tiers `LocalProfiles`, `ConfigImportExport`, `DiagnosticsExport`).
   - **Honestly marked `Unsupported` on wired `258A:010C`:** `HardwareProfiles`, `PowerManagement`, `BatteryRead`, `FirmwareRead`, `PollingRateWrite`.

---

## 4. AULA Desktop Standalone Build & Runtime Verification (`2026-12-13`)

- **Root Cause Fixed:** Compiling `apps/aula-desktop/src-tauri` without the `custom-protocol` Cargo feature caused `tauri-build` (`DEP_TAURI_DEV=true`) and `tauri-codegen` to point WebView2 at `devUrl` (`http://localhost:1420`) instead of embedding `../dist`.
- **Configuration:** Added `custom-protocol = ["tauri/custom-protocol"]` in `apps/aula-desktop/src-tauri/Cargo.toml`, updated `app.security.csp` in `apps/aula-desktop/src-tauri/tauri.conf.json` to include `connect-src 'self' ipc: http://ipc.localhost`, and added `"build:desktop": "tauri build --no-bundle"` in `apps/aula-desktop/package.json` while preserving `npm run tauri dev` HMR.
- **Verified Standalone Binary (Historical Dev Build — Not For Public Distribution):** An earlier local `aula-desktop-tauri.exe` was built with MSVC `vcvars64.bat`; per privacy audit, binaries built without source-path remapping and clean release environments must not be distributed publicly.
- **Verified Runtime Behavior:** Launched updated standalone binary (`PID 20192`, `MainWindowTitle = "SystemCore — AULA F87 / F87 Pro Control"`, `Responding = True`) alongside `76` passing workspace unit/integration tests and zero clippy warnings.
