# Gamepower ULTIMA Wireless — Hardware & Protocol Research Log

> **Status**: Active Investigation (Phase 1 Baseline)  
> **Policy**: Verified observations and unverified hypotheses are strictly separated. No unverified write/firmware commands are executed automatically.

---

## 1. Verified Hardware Identity

### 1.1 2.4 GHz USB Wireless Receiver (Composite Device)

| Property | Verified Value | Source |
|---|---|---|
| Product String | `ULTIMA_2.4G` | Prior USB/HID enumeration |
| Manufacturer String | `THI Headphone` | Prior USB/HID enumeration |
| USB VID | `0x0600` | Prior enumeration & `FH842.Inf` |
| USB PID | `0x036C` | Prior enumeration & `FH842.Inf` |
| Audio Driver | `FH842` (`FH842.sys`) | `C:\Program Files\ULTIMA\ApoDriver\Driver\FH842.Inf` |
| Driver Provider | `C-Media Electronics, Inc.` | `FH842.Inf` (`DriverVer=04/17/2026,11.1.1.0`) |
| Driver Target Hardware ID | `USB\VID_0600&PID_036C&MI_00` | `FH842.Inf` line 35 |
| Driver Class | `Media` (`{4d36e96c-e325-11ce-bfc1-08002be10318}`) | `FH842.Inf` |

### 1.2 HID Interfaces (2.4 GHz USB Mode)

#### HID Interface 3 (Vendor-Defined Usage Page)
- **Usage Page**: `0xFF02`
- **Usage**: `0x0002`
- **Input Report ID**: `0x00` (implicit / single report), **Byte Length**: `65` (1 byte Report ID prefix + 64 bytes payload)
- **Output Report ID**: `0x00`, **Byte Length**: `65` (1 byte Report ID prefix + 64 bytes payload)
- **Feature Report Length**: `0`
- **Descriptor Source**: Windows HIDAPI (reconstructed from Windows HID preparsed data — *not yet cross-verified against a raw USB bus descriptor capture*)
- **Observed Descriptor Bytes (34 bytes)**:
  ```text
  06 02 FF 09 02 A1 01 09 03 15 00
  26 FF 00 75 08 95 40 81 00 09 04
  15 00 26 FF 00 75 08 95 40 91 00 C0
  ```
  *(Decoded: Usage Page `0xFF02`, Usage `0x02`, Application Collection: Input Usage `0x03` 64×8-bit `0..255` Data/Array/Abs; Output Usage `0x04` 64×8-bit `0..255` Data/Array/Abs; End Collection.)*

#### HID Interface 4 (Consumer Control + Vendor Reports)
- **Usage Page**: `0x000C` (Consumer)
- **Usage**: `0x0001` (Consumer Control)
- **Win32 `HidP_GetCaps`**: `InputReportByteLength = 32`, `OutputReportByteLength = 32`, `FeatureReportByteLength = 0`, `NumberInputButtonCaps = 16`, `NumberInputValueCaps = 4`, `NumberOutputValueCaps = 2`
- **Win32 `HidP` Report IDs**: Input `[0x03, 0xBC, 0xFD]`, Output `[0xBC, 0xFD]`
- **Descriptor Source**: Windows HIDAPI (reconstructed — *not raw USB wire capture*)
- **Observed Descriptor Bytes (136 bytes, verified live 2026-11-28 via `system-core hid descriptor --vid 0600 --pid 036C`)**:
  ```text
  05 0C 09 01 A1 01 85 03 09 E9 09 EA 09 E2 09 CD 09 B5 09 B6 09 B3 09 B7
  09 CA 09 CB 09 CC 09 E0 0A 50 01 0A 51 01 09 B0 09 B1 15 00 25 01 75 01
  95 10 81 42 85 BC 06 02 FF 09 01 15 00 25 01 75 08 95 01 81 02 09 10 15
  00 25 01 75 08 95 0E 81 02 85 FD 09 01 15 00 25 01 75 08 95 01 81 02 09
  10 15 00 25 01 75 08 95 1E 81 02 85 BC 09 10 15 00 25 01 75 08 95 0F 91
  02 85 FD 09 10 15 00 25 01 75 08 95 1F 91 02 C0
  ```
- **Verified Decoded Structure**:
  - Input Report ID `0x03`: 16×1-bit Consumer Control media keys (`payload = 2B`, `WinBuf = 3B`)
  - Input Report ID `0xBC` (switches to Vendor Usage Page `0xFF02`): Usage `0x01` (1 byte) + Usage `0x10` (14 bytes) (`payload = 15B`, `WinBuf = 16B`)
  - Output Report ID `0xBC` (Vendor Usage Page `0xFF02`): Usage `0x10` (15 bytes) (`payload = 15B`, `WinBuf = 16B`)
  - Input Report ID `0xFD` (Vendor Usage Page `0xFF02`): Usage `0x01` (1 byte) + Usage `0x10` (30 bytes) (`payload = 31B`, `WinBuf = 32B`)
  - Output Report ID `0xFD` (Vendor Usage Page `0xFF02`): Usage `0x10` (31 bytes) (`payload = 31B`, `WinBuf = 32B`)

### 1.3 Live Phase 1 Read-Only Hardware Verification (2026-11-28)

Verified live via `system-core` CLI on connected `ULTIMA_2.4G` (`VID 0x0600`, `PID 0x036C`, `REV_0100`, Serial `<SYNTHETIC_SERIAL_0001>`, Container `{00000000-0000-4000-8000-000000000001}`, INF `oem27.inf`):

1. **Interface 3 (`MI_03`, `0xFF02:0x0002`)**:
   - `HidD_GetInputReport(0x00, 65)` returned `00` followed by the exact 34-byte Interface 3 HID report descriptor (`06 02 FF ... C0`) zero-padded to 65 bytes (`all_zero=false`, **NOT telemetry** — firmware/EP0 control buffer echo artifact).
   - Passive listening (3s): `0` unsolicited packets.
2. **Interface 4 (`MI_04`, `0x000C:0x0001`)**:
   - `HidD_GetInputReport(0x03, 32)` rejected by device with Win32 error 31 (`ERROR_GEN_FAILURE` / USB control transfer STALL).
   - `HidD_GetInputReport(0xBC, 32)` returned:
     `00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 01 57 01 03 04 1B 01 06 00 00 00 00 00 00 00 00`
     *(First 16 bytes — Report `0xBC`'s declared length — are all `0x00`; non-zero bytes `01 57 01 03 04 1B 01 06` appear at offsets 16..23 beyond Report `0xBC`'s 16-byte boundary inside the 32-byte Windows buffer. Meaning unverified.)*
   - `HidD_GetInputReport(0xFD, 32)` returned:
     `FD 13 7A EF 10 FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF FF 00 00 00 00 00 00 00 00 00 00 00`
     *(Meaning of `13 7A EF 10` unverified.)*
   - Passive listening (3s): `0` unsolicited packets.
3. **Bluetooth PnP Nodes Observed (`ULTIMA_BT`, `VID 0x05D6`, `PID 0x000A`)**:
   - Standard profiles: HFP (`{0000111E-...}`), A2DP (`{0000110B-...}`), AVRCP (`{0000110C-...}`, `{0000110E-...}`), SPP COM4 (`{00001101-...}`), plus custom vendor UUID `{FE010000-1234-5678-ABCD-00805F9B34FB}` (unverified purpose).

### 1.4 Bluetooth Mode

| Property | Verified Value |
|---|---|
| Bluetooth Name | `ULTIMA_BT` |
| Bluetooth VID | `0x05D6` |
| Bluetooth PID | `0x000A` |
| HFP Description | `JL_HFP` |
| A2DP Description | `JL_A2DP` |
| Windows Battery Telemetry | **Verified working** in Bluetooth mode (real battery percentage readable by Windows) |
| Dual-Mode Concurrency | **Not supported** — Bluetooth and 2.4 GHz modes cannot operate simultaneously |

### 1.5 Installed Vendor Software Artifacts (Verified on Local Machine)

Path: `C:\Program Files\ULTIMA`
- `UI\XearONE.exe` (1,144,320 bytes) — .NET desktop UI
- `UI\CmHidra.dll` (493,496 bytes) — C-Media HID SDK library
- `UI\CmFirmwareUpdateSDK.dll` (603,576 bytes) — C-Media Firmware Update SDK
- `UI\CmDevite.dll` (523,704 bytes) — C-Media device library
- `UI\CmXearSDK.dll` (1,283,512 bytes) — C-Media Xear audio DSP SDK
- `UI\CmResoDots.dll` (149,944 bytes)
- `UI\Configs\Settings.json`: contains `"LEDControlDevice_VID": "0600"`
- `UI\Configs\`: `DefaultProfiles.json`, `EQPreset.json`, `EQ2Preset.json`, `HeadTracking.json`, `LEDColorArrayConfig.json`, `LEDDefaultConfig.json`
- `ApoDriver\Driver\FH842.Inf` + `x64\FH842.sys` + `fh842.cat`

---

## 2. Recorded Experiments & Negative Results

Do **not** blindly repeat failed probes without a new hypothesis or capture evidence.

| # | Target | Action | Observed Result | Interpretation |
|---|---|---|---|---|
| 1 | Windows USB PnP properties | Inspected device properties for battery keys | No battery property present | Windows does not expose native battery telemetry on the 2.4 GHz USB receiver |
| 2 | HID Interface 3 (`0xFF02`/`0x0002`) | Passive HID listening | No input reports received | Device does not emit periodic unsolicited telemetry on Interface 3 (or requires host polling/handshake) |
| 3 | HID Interface 3 | Sent C-Media `55 65 01` battery query | No response | Either unsupported command, wrong framing/interface, or non-C-Media wireless MCU protocol |
| 4 | `CmFirmwareUpdateSDK.dll` | Initialized SDK and queried VID/PID | SDK initialized, but device not found | SDK may expect different PID/bootloader mode or different HID bridge than `0600:036C` |
| 5 | HID Interface 3 | Sent `0xFE`-prefixed alternative protocol probe | No response | Probe format did not trigger a reply |
| 6 | HID Interface 4 (`0x000C`/`0x0001`) | Read `0xBC` (16 B) and `0xFD` (32 B) input reports across connect, charge, and power-off states | Readable, but payload showed no observable state delta across tests | May be static/unpopulated Windows input report buffers, or require a prior Output report trigger before reading |

**Current Verified Conclusion**: Real battery telemetry has **not** been obtained over 2.4 GHz USB to date. However, current negative results do **not** definitively prove the 2.4 GHz hardware cannot report battery state. SystemCore MUST report `BatteryRead` over 2.4 GHz as `Unknown` and NEVER display a fake or default percentage.

---

## 3. Hypotheses & Open Questions (Unverified)

1. **Controller Architecture Hypothesis**:
   - The `JL_HFP` / `JL_A2DP` Bluetooth profile descriptions strongly suggest a **JieLi (JL)** Bluetooth/wireless audio SoC on the headset side, paired with a C-Media USB audio/HID bridge (`FH842` / `VID 0x0600`) on the 2.4 GHz dongle—or a dual-chip architecture. Physical chip markings have **not** been verified.
2. **Interface 4 Report `0xBC` / `0xFD` Hypothesis**:
   - Because `0xBC` (16 B) and `0xFD` (32 B) are declared as **Input/Output** reports on Interface 4 (unusual for plain Consumer Control), one or both may serve as command/response channels (e.g., LED control, headset link status, or JieLi/C-Media passthrough) that only update after sending a valid Output report.
3. **Vendor Software Protocol Hypothesis**:
   - Static inspection of `XearONE.exe` (via ILSpy) and `CmHidra.dll` / `CmDevite.dll` exports, combined with USBPcap + Wireshark capture while toggling LED/EQ/settings in `XearONE.exe`, is the safest next step to discover valid host-to-device framing on Interface 3 and Interface 4 without sending blind probes.

---

## 4. Planned Next Research Steps (Phase 2)

1. Capture real live diagnostics with `system-core diagnostics export --vid 0600 --pid 036C` whenever the 2.4 GHz dongle is attached.
2. Capture raw USB descriptors from the parent USB hub (`IOCTL_USB_GET_DESCRIPTOR_FROM_NODE_CONNECTION`) to compare against HIDAPI's reconstructed descriptors.
3. Inspect `XearONE.exe` (managed .NET assembly) and `CmHidra.dll` exports read-only to catalog exact report IDs and command opcodes used by the vendor UI.
4. Perform passive USBPcap capture while running `XearONE.exe` to observe real host↔dongle traffic on Interfaces 3 & 4.
