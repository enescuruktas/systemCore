# Gamepower ULTIMA Wireless — Hardware & Protocol Research Log

> **Status**: Closed — Reusable Device Investigation Reference (`2026-11-29`)  
> **Policy**: Verified Facts, Strong Hypotheses, and Unverified Assumptions are strictly separated. No unverified write/firmware commands are executed automatically. Negative software probe results do **not** constitute proof that hardware telemetry is physically impossible.

---

## 0. Investigation Summary & Capability Matrix

### 0.1 Verified Hardware Identities Across Operating Modes

| Mode | VID:PID | USB/BT Product & Manufacturer | Verified Silicon / Driver | Mutually Exclusive? |
|---|---|---|---|---|
| **2.4 GHz Wireless Dongle** | `0600:036C` | `ULTIMA_2.4G` / `THI Headphone` (Serial `<SYNTHETIC_SERIAL_0001>`) | Zhuhai JieLi `BR28`-family wireless transceiver (`MI_03` matches JieLi `custom_hid.c` 34/34B) + C-Media `FH842.sys` UAC1 audio driver on `MI_00` | Yes (cannot run simultaneously with BT or wired audio) |
| **Bluetooth Mode** | `05D6:000A` | `ULTIMA_BT` (`JL_HFP`, `JL_A2DP`, `JL_SPP` COM4; UUID `{FE010000-1234-5678-ABCD-00805F9B34FB}`) | Zhuhai JieLi (`0x05D6` BT SIG Company ID) | Yes |
| **USB-C Wired Mode** | `7018:8F20` | `ULTIMA_WR` / `Jieli Technology` (Serial `<SYNTHETIC_SERIAL_0001>`) | Zhuhai JieLi **`BR28`** (`JL7018` / `AC701N`, `pi32v2` ISA; confirmed via `USBSTOR\DISK&VEN_BR28&PROD_UDISK&REV_1.00`) + inbox `usbaudio` | Yes |

### 0.2 Capability Support Matrix

| Capability | 2.4 GHz Dongle (`0600:036C`) | Bluetooth (`05D6:000A`) | USB-C Wired (`7018:8F20`) | Evidence Basis |
|---|---|---|---|---|
| **Battery Telemetry (`BatteryRead`)** | **`Unknown`** (`DataProvenance::Unavailable`) | **`Supported`** (`Measured`, when connected) | **`Unsupported`** | 14 software-only experiments yielded no 2.4 GHz battery channel; Windows exposes `DEVPKEY_Bluetooth_Battery` in BT mode; wired exposes 51B Consumer Control HID only. |
| **USB Audio Playback/Capture** | **`Supported`** (`FH842.sys` UAC1) | **`Supported`** (A2DP/HFP) | **`Supported`** (`usbaudio` UAC1) | Live verified via WASAPI and USB Configuration Descriptors. |
| **HID Consumer Keys (`0x03`)** | **`Supported`** (`MI_04`, 3B Input) | **`Supported`** (AVRCP/HFP) | **`Supported`** (`MI_04`, 51B Consumer Control) | Verbatim wire HID Report Descriptors verified. |
| **HID Feature Reports** | **`Unsupported`** (`FeatureReportByteLength = 0`) | N/A | **`Unsupported`** (`0B`) | Verified across wire descriptors, `HidP_GetCaps`, and WinUSB. |
| **Raw Wire Descriptor Read** | **`Supported`** (via USBPcap / WinUSB; `usbhub3` IOCTL `0x22` rejected with Win32 error 31) | N/A | **`Supported`** (Config/Interface descriptors via Hub IOCTL) | Verified on `MI_03` (`34B`) and `MI_04` (`99B`). |
| **Vendor Firmware Info / Update** | **`Unknown`** | **`Unknown`** | **`Supported`** (Silicon ID `BR28` via UDISK Inquiry; upgrade stub unexercised) | `CmFirmwareUpdateSDK` / `CmDevite.dll` do not match `0600:036C`; JieLi RCSP & `cfg_tool` silent on `MI_03`. |
| **RGB / LED Control** | **`Unknown`** (`CmDevite.dll` cannot open device) | **`Unknown`** | **`Unsupported`** | `CmDevite.dll` only targets `CMA201`/`CMA196`/`CMA206` via `STRING 0x50` (STALLed by `0600:036C`). |

---

## 1. Verified Hardware Identity & USB Topology (Live Verified 2026-11-28)

### 1.1 2.4 GHz USB Wireless Receiver (Composite Device)

| Property | Verified Value | Source |
|---|---|---|
| Product String | `ULTIMA_2.4G` | Live USB String Descriptor (`iProduct`) & Win32 HID |
| Manufacturer String | `THI Headphone` | Live USB String Descriptor (`iManufacturer`) & Win32 HID |
| Serial Number String | `<SYNTHETIC_SERIAL_0001>` *(redacted)* | Live USB String Descriptor (`iSerialNumber`) |
| USB VID / PID / Rev | `0x0600` / `0x036C` / `bcdDevice 0x0100` (`bcdUSB 0x0110`) | `IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX` & USBPcap |
| Host Controller / Hub | `AMD USB 3.20 eXtensible Host Controller` → `USB\ROOT_HUB30\SYNTHETIC_HUB_0` | `system-core usb list` |
| Port / Address / Speed | Port `8`, Device Address `2` → `12` (after replug), Full Speed (`12 Mbps`), `MaxPower = 100 mA`, `EP0 MaxPacket = 64B` | Hub IOCTL & `captures/ultima-session.pcap` |
| DriverKey / Container | `{36fc9e60-c465-11cf-8056-444553540000}\0000` / `{00000000-0000-4000-8000-000000000001}` *(synthetic)* | `IOCTL_USB_GET_NODE_CONNECTION_DRIVERKEY_NAME` / SetupAPI |
| Audio Driver (`MI_00`) | `FH842` (`FH842.sys`, `oem27.inf`, C-Media `11.1.1.0`, `04/17/2026`) | `FH842.Inf` & SetupAPI |

### 1.2 Live USB Configuration Descriptor Tree (`wTotalLength = 279 bytes`, 5 Interfaces)

Verified via `system-core usb descriptors --vid 0600 --pid 036C`, `system-core usb endpoints`, and `captures/ultima-session.pcap`:

| Interface | Class / SubClass | Endpoints (Wire) | HID Class Descriptor (Wire) | Verbatim Wire vs Windows HIDAPI |
|---|---|---|---|---|
| **IF 0** (Alt 0) | Audio Control (`0x01/0x01`) | None | N/A | N/A |
| **IF 1** (Alt 0/1) | Audio Streaming (`0x01/0x02`) | Alt 1: `EP 0x03 OUT` Isochronous `192B`, Interval `1` | N/A | N/A |
| **IF 2** (Alt 0/1) | Audio Streaming (`0x01/0x02`) | Alt 1: `EP 0x83 IN` Isochronous `96B`, Interval `1` | N/A | N/A |
| **IF 3** (Alt 0) | HID (`0x03/0x00`) | `EP 0x84 IN` Interrupt **`64B`** (Int `1`), `EP 0x04 OUT` Interrupt **`64B`** (Int `1`) | **`bcdHID = 0x0201`**, `WireReportDescLen = 34B` | **BYTE-FOR-BYTE IDENTICAL (`34B == 34B`)** (USBPcap Frame #49) |
| **IF 4** (Alt 0) | HID (`0x03/0x00`) | `EP 0x82 IN` Interrupt **`16B`** (Int `1`), `EP 0x02 OUT` Interrupt **`16B`** (Int `1`) | **`bcdHID = 0x0100`**, **`WireReportDescLen = 99B`** | **99B wire vs 136B HIDAPI — EXACTLY SAME 3 REPORTS (`0x03`, `0xBC`, `0xFD`)** (USBPcap Frame #59) |

---

## 2. Verbatim USB Wire HID Report Descriptors (USBPcap Verified 2026-11-28)

Captured during controlled physical dongle hotplug in `captures/ultima-session.pcap` (`146` total frames, `100%` isolated to `0600:036C` across dynamic address change `4.2 → 4.12`, zero keyboard/mouse leakage).

### 2.1 Interface 3 (`MI_03`, Frame #46/#49 — 34 Bytes Exact)

```text
06 02 FF 09 02 A1 01 09 03 15 00 26 FF 00 75 08 95 40 81 00 09 04 15 00 26 FF 00 75 08 95 40 91 00 C0
```

- **Comparison**: Byte-for-byte identical to Windows HIDAPI's 34-byte descriptor (`Usage Page 0xFF02`, `Usage 0x02`, 64-byte Input + 64-byte Output, implicit Report ID `0x00`, 0 Feature reports).

### 2.2 Interface 4 (`MI_04`, Frame #56/#59 — 99 Bytes Exact)

```text
05 0C 09 01 A1 01
85 03 15 00 25 01 09 E9 09 EA 09 E2 09 CD 09 B5 09 B6 09 B3 09 B7
09 CA 09 CB 09 CC 09 E0 0A 50 01 0A 51 01 09 B0 09 B1 75 01 95 10 81 42
06 02 FF 09 01 85 BC 75 08 95 0F 09 10 81 02 75 08 95 0F 09 10 91 02
06 02 FF 09 01 85 FD 75 08 95 1F 09 10 81 02 75 08 95 1F 09 10 91 02
C0
```

### 2.3 Exact Technical Explanation: Wire 99B vs Windows HIDAPI 136B

| Aspect | Verbatim USB Wire (`99 bytes`, Frame #59) | Windows HIDAPI Reconstructed (`136 bytes`) |
|---|---|---|
| Global `Logical Min/Max` | Declared once (`15 00 25 01` → `0..1`) under Report `0x03`, inherited by `0xBC` and `0xFD` (firmware SDK quirk: never updated to `255`). | Re-emitted explicitly (`15 00 25 01`) before every split `HidP_ValueCaps` field (+24 bytes). |
| Local Usages on `0xBC` / `0xFD` | Two Local Usages (`09 01`, `09 10`) before a single `Input(Data,Var,Abs)` with `Report Count 15` (`0x0F`) or `31` (`0x1F`). Per USB HID 1.11 §6.2.2.8, byte 0 gets Usage `0x01` and bytes `1..14`/`1..30` repeat Usage `0x10`. | Windows `hidparse.sys` splits each into two `HidP_ValueCaps` (`Usage 0x01` × `1` and `Usage 0x10` × `14`/`30`), causing HIDAPI to emit two separate `Input` items per Report ID. |
| Report Ordering | Input + Output grouped inline per Report ID (`0xBC In`, `0xBC Out`, `0xFD In`, `0xFD Out`). | Re-grouped by report kind (`0x03 In`, `0xBC In`, `0xFD In`, then `0xBC Out`, `0xFD Out`), repeating `85 BC` / `85 FD`. |
| **Hidden Reports / Battery Usage Pages?** | **NONE.** Strictly `In [0x03(3B), 0xBC(16B), 0xFD(32B)]`, `Out [0xBC(16B), 0xFD(32B)]`, `Feat []`. | Identical report IDs and byte lengths (verified by unit test `wire_99b_and_hidapi_136b_ultima_if4_descriptors_yield_identical_report_surface`). |

---

## 3. Physical USBPcap Session Analysis (`captures/ultima-session.pcap`, 84.3s, 146 Frames)

| Window (`t`) | Frames | Observed USB Wire Activity | Engineering Interpretation |
|---|---|---|---|
| `0.000s` | `#1–#6` | USBPcap `--inject-descriptors` snapshot (`bus 4, addr 2`, `0600:036C`). | Confirms initial target identity. |
| `4.665s–6.751s` | `#7–#18` | **Dongle unplugged**: `EP 0x82`/`0x84` Interrupt IN canceled (`USBD_STATUS_CANCELED`); `#10` & `#12` returned 32 zero bytes with **`USBD_STATUS_INVALID_PARAMETER (0x80000300)`**; `URB_FUNCTION_ABORT_PIPE`. | Proves Frames `#10`/`#12` are OS disconnect error artifacts, NOT hardware packets. Native parser filters `usbd_status != 0`. |
| `14.549s–14.639s` | `#19–#61` | **Dongle replugged (`bus 4, addr 12`)**: Standard enumeration + `SET_IDLE(0)` + `GET_DESCRIPTOR(HID Report 0x22)` for IF 3 (`34B`, `#49`) and IF 4 (`99B`, `#59`) + standing `EP 0x84` (`#50–#51`) and `EP 0x82` (`#60–#61`) Interrupt IN URBs posted. | Clean hotplug capture; both HID interrupt pipes armed and listening continuously. |
| `14.622s–14.649s` | `#44,#47,#48,#53,#54,#57,#58,#62–#68` | **`FH842.sys` C-Media driver probes on EP0**: `STRING 0x50` → STALL; `STRING 0x32` → STALL; Vendor Device `0x40 bReq=0x11 data=[0E 55 DB 64 B4 9D 68 90]` → STALL; Vendor IF `0xC1 bReq=0x81/0x86 wVal=0x0800 wIdx=0x0300` → STALL; **`0xC1 bReq=0x81 wVal=0x02FF wIdx=0x0300` (9B & 41B) → returned `05 0C 09 01 A1 01 85 03 15 ...`**! | **1)** Proves dongle silicon is NOT C-Media (STALLs all C-Media handshakes). **2)** Proves **dongle EP0 stale-buffer echo bug**: `05 0C 09 01 ...` is the verbatim start of IF 4's 99B HID report descriptor loaded into EP0 FIFO 4 ms earlier in Frame `#59` (same firmware quirk seen on IF 3 `GetInputReport(0x00)`!). |
| `14.649s–17.273s` | `#69–#142` | Standard UAC1 Audio `GET_CUR`/`GET_MIN`/`GET_MAX`/`GET_RES`/`SET_CUR` (Mute, Volume, Selector) + repeated `GET_DESCRIPTOR(STRING)` (`ULTIMA_2.4G`/`THI Headphone`). | Normal Windows Audio / PnP initialization. |
| **`17.273s–84.292s`** | *(0 frames)* | **67 seconds of physical operations (headset OFF → ON / 2.4 GHz link-up, wall-adapter charge start → stop)**: **ZERO** Interrupt IN packets on `EP 0x82` or `EP 0x84`, **ZERO** `GET_REPORT`/`SET_REPORT`, **ZERO** LED Output reports. | **VERIFIED FACT**: The 2.4 GHz dongle emits **zero unsolicited USB HID packets** on headset power, wireless link, or wall-adapter charging transitions. |
| `84.292s–84.297s` | `#143–#146` | UAC1 `SET_CUR VOLUME_CONTROL` (`BB FD` = `-2.27 dB`) on Audio IF 0 (L/R channels). | Audio volume sync only. |

---

## 4. Critical Post-Replug Discovery on Interface 4 (`0xBC` vs `0xFD`)

Running a strictly read-only `system-core research probe --vid 0600 --pid 036C --profile ultima-if4-readonly --samples 1` immediately after the physical replug/power/charge session revealed a major state change:

| Report ID | Pre-Replug (`captures/ultima-if4-probe-a.json`, 6 samples) | Post-Cold-Replug (`captures/ultima-if4-post-session.json`) | Verified Technical Meaning |
|---|---|---|---|
| **`0x03`** (3B) | `USBD_STATUS_STALL_PID` (`Win32 error 31`) | `USBD_STATUS_STALL_PID` (`Win32 error 31`) | Consumer key report; does not support EP0 `GET_REPORT`. |
| **`0xBC`** (16B declared) | `00*16 \| 01 57 01 03 04 1B 01 06 \| 00*8` (at 32B) | `00*16` (at 16B) / `00*16 \| 01 57 01 03 04 1B 01 06 \| 00*8` (at 32B) | **CORRECTED BY STAGE B WINUSB (`2026-11-29`)**: Direct `WinUsb_ControlTransfer` proved `wLength=16` returns `00*16` (16B) while `wLength=32` returns `32B` (`00*16 \| 01 57 01 03 04 1B 01 06 \| 00*8`). The extra 16 bytes are **NOT Windows HID padding**—they are transmitted directly by the **dongle firmware's EP0 `GET_REPORT(0xBC)` handler** reading past its 16-byte buffer into adjacent firmware memory when `wLength=32` is requested. |
| **`0xFD`** (32B declared) | **`FD 13 7A EF 10 FF*16 00*11`** | `00*32` immediately post-replug; `FD 13 7A EF 10 FF*16 00*11` after reboot & in WinUSB | **VERIFIED FACT**: Volatile RAM buffer (`[0xFD, Len=0x13 (19B), 7A EF 10, 16×0xFF]`) that resets to `0x00` on cold replug and returned identical bytes across 2 days and direct ULTIMA WASAPI playback. Its exact firmware role remains **unverified** without firmware disassembly; no correlation with audio, XearONE, power, or charging was observed. |

---

## 5. Vendor Software Reverse Engineering & JieLi RCSP Evaluation

### 5.1 `XearONE.exe`, `CmDevite.dll` Disassembly & Native Binaries (Verified `2026-11-28` / `2026-11-29`)
1. **`XearONE.exe` CANNOT read battery from `0600:036C`**: `PanelBattery`/`RebuildBatteryCenter` requires HID Report ID `0x55` (`[0x55, 0x65, 0x01]`). Zero references to `0xBC`, `0xFD`, `0xFF02`, or `0600:036C` battery exist in `XearONE.exe`.
2. **`CmFirmwareUpdateSDK.dll`**: Only supports `CMA196`, `CMA206`, `CM2025` (`0D8C:0337`), `CM2206` (`0D8C:0352`, `3837:6005`). No `.ufw`/`.bin` firmware files exist in `C:\Program Files\ULTIMA`.
3. **`CmDevite.dll` x86_64 Disassembly (`led-spektroliitti` + `hid-kheh-a`) — VERIFIED FACT**:
   - **Device Matching (`0x180009120`, `0x18000ADA0`, `0x18000BC00`)**: Queries USB String Descriptor **`0x50` (`"CmString50"`)** and matches against a static `HashMap` containing **ONLY 3 C-Media chips**: `"CMA201"`, `"CMA196"` (10 ms), and `"CMA206"` (25 ms). Because `0600:036C` **STALLs** `STRING 0x50` (USBPcap Frame `#44/#47`), `CmDevite.dll` **never opens or writes to `ULTIMA_2.4G`**, despite `Settings.json` setting `"LEDControlDevice_VID": "0600"`.
   - **Exact Output Report Protocol (`0x18000C1B8..0x18000C690` → `HidD_SetOutputReport`, 16 bytes, Report ID `0xFF`, NO checksum)**:
     - Stop/Prep: `FF 02 00*14`
     - Mode Header: `FF 03 <mode:u8> <count:u16_le> <dwell_ms:u16_le> 00*9`
     - Color Chunks (4 RGB pixels / 12B per report): `FF 04 <pixel_offset:u16_le> <R,G,B × up to 4>`
     - Commit/Start: `FF 01 00*14`
   - **Conclusion**: `CmDevite.dll` never uses `0xBC` or `0xFD` and did NOT populate `0xFD`. (Occurrences of `FE DC BA` in `CmDevite.dll`/`CmHidra.dll`/`CmFirmwareUpdateSDK.dll` are standard SHA-1/MD5 IV constants `01 23 45 67 89 ab cd ef fe dc ba 98 76 54 32 10`, not JieLi RCSP.)
4. **Live `0xFD` & `0xBC` Cross-Day & Direct ULTIMA WASAPI Verification (`2026-11-29`) — VERIFIED FACT**:
   - After overnight reboot (`LastArrivalDate: 2026-11-29 09:14:09`), **before** launching `XearONE.exe` or playing audio, `0xFD` returned the exact same 21 bytes observed on `2026-11-28`: `FD 13 7A EF 10 FF*16 00*11`.
   - *(Correction)* The initial `Wav_Guitar.wav` test routed to Windows' default speaker output rather than ULTIMA. A corrected test streamed 2,500 ms directly to `[Kulaklıklar (ULTIMA_2.4G)]` (`{0.0.0.00000000}.{00000000-0000-4000-8000-000000000002}`, 48 kHz/32-bit/8ch) via WASAPI `IAudioClient` without altering the default audio device, probing `0xBC` and `0xFD` **before**, **during** (active `EP 0x03` Iso OUT), and **after** playback: **zero byte change** in either `0xBC` or `0xFD`. Launching `XearONE.exe -log:Debug` (5 s) likewise produced zero change.
   - Neither `01 57 01 03 04 1B 01 06` nor `FD 13 7A EF 10` appears anywhere in the 279-byte USB Configuration Descriptor or in any binary under `C:\Program Files\ULTIMA`.
   - **Evidence-Bounded Verdict on `0xFD`**: Structurally `[ReportID=0xFD, Len=0x13 (19B), Header=7A EF 10, 16×0xFF]`. Across all observed tests (two separate days, direct ULTIMA audio stream, `XearONE.exe`, headset OFF/ON, and wall-adapter charging), `0xFD` showed **zero dynamic battery/charge variation**; its exact internal firmware purpose remains **unverified** until firmware analysis.
5. **`FH842.sys` (`MI_00`)**: C-Media UAC audio + Xear DSP only; its own vendor EP0 handshakes (`STRING 0x50/0x32`, `0x40 bReq=0x11`) all STALL on this dongle.

### 5.2 Bluetooth Mode (`ULTIMA_BT`, `05D6:000A`), JieLi SDK Source Match & Stage B WinUSB Results
- **Bluetooth Mode**: Verified `JL_HFP`, `JL_A2DP`, `JL_SPP` (COM4), JieLi UUID `{FE010000-1234-5678-ABCD-00805F9B34FB}`, and Windows OS battery reading. Bluetooth and 2.4 GHz modes are mutually exclusive.
- **Exact JieLi SDK Source Match (VERIFIED FACT)**:
  - `MI_03`'s verbatim 34-byte HID descriptor (`06 02 FF 09 02 A1 01 09 03 15 00 26 FF 00 75 08 95 40 81 00 09 04 15 00 26 FF 00 75 08 95 40 91 00 C0`) is **byte-for-byte identical (34/34 bytes)** to Zhuhai JieLi's official `apps/common/device/usb/device/custom_hid.c` (`sHIDReportDesc[]` in `AC695N`/`AC701N`/`AC706N` SDKs), which exposes `custom_hid_tx_data()` and `custom_hid_set_rx_hook()` for `cfg_tool` (`5A AA`) and custom vendor protocols.
  - `MI_04`'s Consumer Control descriptor (`85 03 ... 0A 50 01 0A 51 01 09 B0 09 B1`) matches JieLi's `interface/driver/device/usb/device/hid.h` (`BALANCE_LEFT`/`BALANCE_RIGHT`/`PLAY`/`PAUSE` under `REPORT_ID 3`). Reports `0xBC` (16B) and `0xFD` (32B) under `0xFF02` are OEM/custom additions not found in public upstream JieLi SDKs.
  - Combined with `05D6:000A` (`JL_HFP`/`JL_SPP`) and Full-Speed UAC1 (`bcdUSB 0x0110`), the silicon belongs to the **JieLi dual-mode 2.4G + BT gaming audio SoC family** (Strong Hypothesis: `AC701N`/`BR28`, `AC700N`/`BR36`, `JL701N`, or `AC697N`/`BR35`, `pi32v2`/`q32s` ISA).
- **Stage B Direct WinUSB Verification (`2026-11-29`, `captures/stageb-mi04-winusb.json`, `stageb-mi03-winusb-*.json`)**:
  - Executed sequentially on **one interface at a time** using Microsoft-signed inbox `C:\Windows\INF\winusb.inf` (zero unsigned drivers, `MI_00` `FH842.sys` untouched), with full rollback to `input.inf` (`HidUsb`) verified after each interface.
  - **`MI_04` Direct WinUSB**: `GET_DESCRIPTOR(0x22, 99)` returned exact 99B wire descriptor; `GET_REPORT(0xBC, wLength=16)` returned `16B` (`00*16`); `GET_REPORT(0xBC, wLength=32)` returned `32B` (`00*16 | 01 57 01 03 04 1B 01 06 | 00*8`) — **disproving the Windows HID padding hypothesis** and proving the dongle firmware itself returns `wLength` bytes; `GET_REPORT(0xFD, wLength=32)` returned `FD 13 7A EF 10 FF*16 00*11`; `GET_REPORT(0x03, wLength=3)` STALLed; `EP 0x82` IN timed out (`0B`).
  - **`MI_03` Direct WinUSB**: `GET_DESCRIPTOR(0x22, 34)` returned exact 34B descriptor; **`GET_REPORT(0x00, wLength=64)` ALSO returned 34B (`06 02 FF ... C0`) directly over WinUSB** — proving this is a dongle firmware EP0 behavior, not a Windows HID artifact; passive `EP 0x84` IN timed out (`0B`).
  - **JieLi RCSP over `MI_03` (`EP 0x04` → `EP 0x84`)**: Read-only `CMD_GET_TARGET_INFO (0x03)` (`64B`) and `CMD_GET_SYS_INFO (0x07)` (`64B`) were ACKed by `EP 0x04` OUT (`transferred_bytes=64`), but `EP 0x84` IN timed out (`0B` after 1000 ms) for both.
  - *USBPcap Note*: `captures/ultima-stageb-winusb.pcap` contains only the 24B PCAP header (`0` frames) because `Stop-Process -Force` terminated `USBPcapCMD.exe` before flushing its user-mode buffer; wire-level results above are directly verified by `winusb.sys` (`WinUsb_ControlTransfer`/`ReadPipe`/`WritePipe`).

---

## 6. Recorded Experiments & Negative Results

| # | Target | Action | Verified Result | Classification |
|---|---|---|---|---|
| 1 | Windows USB PnP properties | Inspected device properties | No battery key exposed on 2.4 GHz USB | Verified Fact |
| 2 | HID IF 3 (`0xFF02:0x0002`) | Passive listen + C-Media `55 65 01` + `0xFE` probe | 0 packets / no reply (`55 65 01` is C-Media Report ID `0x55` only) | Verified Fact |
| 3 | `CmFirmwareUpdateSDK.dll` | Init + query `0600:036C` | Device not found (SDK targets CMA196/206/CM2025/2206) | Verified Fact |
| 4 | HID IF 3 (`MI_03`) | `HidD_GetInputReport(0x00, 65)` | Echoed 34B IF 3 descriptor + zero padding (EP0 buffer echo, not telemetry) | Verified Fact |
| 5 | HID IF 4 (`MI_04`) | `HidD_GetInputReport(0x03, 32)` | USB STALL (`Win32 error 31`) | Verified Fact |
| 6 | HID IF 4 (`MI_04`) | `HidD_GetInputReport(0xBC, 32)` & `(0xFD, 32)` pre-replug (6 samples) vs post-replug | `0xBC` static (`00*16` + over-read `01 57 01 03 04 1B 01 06`); `0xFD` changed from `FD 13 7A EF 10 FF*16` → `00*32` | Verified Fact |
| 7 | USB Hub IOCTL `0x22` | `IOCTL_USB_GET_DESCRIPTOR_FROM_NODE_CONNECTION(0x22)` | Rejected by `usbhub3.sys` (`Win32 error 31`) on both IF 3 & IF 4 | Verified Fact |
| 8 | USBPcap (`\\.\USBPcap4`, `ultima-session.pcap`) | 84.3s capture: unplug/replug + headset OFF/ON + wall-adapter charge start/stop | Captured verbatim 34B IF 3 + 99B IF 4 wire descriptors; `0` unsolicited HID packets during power/link/charge; `FH842.sys` vendor probes STALL & trigger EP0 descriptor echo | Verified Fact |
| 9 | `CmDevite.dll` x86_64 disassembly (`dumpbin`) | Traced `CmInit`, `CmDisableLed`, `CmEnableLedSolidColorMode`, `HidD_SetOutputReport` | Matches ONLY `CMA201`/`CMA196`/`CMA206` via `STRING 0x50`; sends 16B Report `0xFF` (`FF 02/03/04/01`, no checksum); cannot target `0600:036C` (`STRING 0x50` STALL) | Verified Fact |
| 10 | Direct ULTIMA WASAPI playback + XearONE (`2026-11-29`) | Streamed 2.5s directly to `Kulaklıklar (ULTIMA_2.4G)` (`IAudioClient`) + `XearONE.exe -log:Debug` (5s); probed `0xBC`/`0xFD` before/during/after | `0xFD` remained identical `FD 13 7A EF 10 FF*16 00*11` and `0xBC` unchanged before, during active `EP 0x03` Iso OUT, and after playback | Verified Fact |
| 11 | Stage B Direct WinUSB on `MI_04` (`2026-11-29`) | Temporary signed inbox `winusb.inf` on `MI_04` only; `GET_DESCRIPTOR(0x22,99)`, `GET_REPORT(0xBC,16/32)`, `GET_REPORT(0xFD,32)`, `GET_REPORT(0x03,3)`, `EP 0x82` IN → rollback `input.inf` | `0xBC` returned `16B` (`00*16`) at `wLength=16` and `32B` (`00*16\|01 57 01 03 04 1B 01 06\|00*8`) at `wLength=32` (disproves Windows padding hypothesis); `0xFD` verbatim; `0x03` STALL; `EP 0x82` timeout; `HidUsb` restored cleanly | Verified Fact |
| 12 | Stage B Direct WinUSB on `MI_03` (`2026-11-29`) | Temporary signed inbox `winusb.inf` on `MI_03` only; `GET_DESCRIPTOR(0x22,34)`, `GET_REPORT(0x00,64)`, passive `EP 0x84`, RCSP `0x03` & `0x07` on `EP 0x04` → `EP 0x84` → rollback `input.inf` | `GET_REPORT(0x00,64)` returned 34B descriptor directly over WinUSB (firmware behavior); RCSP `0x03`/`0x07` ACKed on `EP 0x04` (`64B`) with `0B` timeout on `EP 0x84`; `HidUsb` & `MI_00` audio restored cleanly | Verified Fact |
| 13 | JieLi `cfg_tool` (`5A AA A5`) over existing `MI_03` HID (`2026-11-29`) | Sent 4 strictly read-only documented `ONLINE_SUB_OP_QUERY_BASIC_INFO` (`0x00000023` & `0x00000400`, `ci_crc16` poly `0x1021` init `0x0000`) frames via `WriteFile` (65B) + pre-armed overlapped `ReadFile` (600 ms timeout); zero driver change | All 4 writes succeeded (`65B`), all 4 reads timed out (`0B`); also confirmed `cfg_tool.h` defines no battery query opcode (`cfg_tool` is disabled or unbound in production firmware) | Verified Fact |

---

## 7. Software-Only OEM, Bootloader & Final Engineering Verdict (`2026-11-29`)

With physical hardware intervention explicitly out of scope, all pure-software host, OEM, and bootloader avenues have been evaluated:

- **OEM / Equivalent Devices**:
  - `VID 0x0600` (`THI Headphone`, `FH842.sys` / `XearONE.exe`) appears across regional white-label gaming headset rebrands (**GamePower** — *Ultima Wireless*, *Aero Ultra*, *Tinker*, *Airmars* — and OEM catalog identifier **SJK**), combining a C-Media `FH842.sys` audio DSP driver on `MI_00` with a **Zhuhai JieLi** wireless transceiver (`MI_03` matches JieLi `custom_hid.c` 34/34 bytes; Bluetooth mode `05D6:000A` uses Zhuhai JieLi's official Bluetooth SIG Company ID `0x05D6` + `JL_SPP`/`JL_HFP`).
  - Neither `Sapd/HeadsetControl`, `OpenRGB`, nor public driver/firmware archives document any 2.4 GHz battery protocol for `0600:036C` or OEM Report IDs `0xBC` / `0xFD`, and no public `.ufw`/`.bin` firmware updater exists for this ODM variant.
- **Pure-Software Bootloader / Firmware Read Feasibility**:
  - **Not achievable from a standard PC xHCI USB port alone**: `0600:036C` exposes no USB DFU (`0xFE/0x01`) or Mass Storage interface, and `MI_03` (`custom_hid.c`) does not answer JieLi RCSP (`FE DC BA`) or JieLi `cfg_tool` (`5A AA A5`).
  - Entering JieLi MaskROM `UBOOT1.00` without opening the enclosure requires bit-banging the 16-bit `USB_KEY` (`0x16EF`) sequence on USB `D-`/`D+` at power-on using an external microcontroller/JieLi updater key (a standard PC USB host controller cannot bit-bang `D+`/`D-`).
- **Definitive Software-Only Status for `ULTIMA_2.4G` (`0600:036C`) — INVESTIGATION CLOSED (`2026-11-29`)**:
  - **Wired Headset Inspection (`7018:8F20`, `ULTIMA_WR`, Live Verified `2026-11-29`)**:
    - `iManufacturer = "Jieli Technology"`, `iProduct = "ULTIMA_WR"`, `iSerialNumber = "<SYNTHETIC_SERIAL_0001>"` (same default JieLi SDK serial as `0600:036C`), `bcdUSB = 0x0110`, `bcdDevice = 0x0100`, `wTotalLength = 270B`, 5 interfaces:
      - **IF 0 (`MI_00`)**: Mass Storage (`0x08/0x06/0x50`, `EP 0x81 IN / EP 0x01 OUT` Bulk 64B, `USBSTOR\DISK&VEN_BR28&PROD_UDISK&REV_1.00`, `Size = empty`, `Partitions = 0`, `FirmwareRevision = 1.00`). **Definitively confirms Zhuhai JieLi `BR28` (`JL7018` / `AC701N`, `pi32v2` ISA) silicon without opening hardware.** In JieLi SDKs (`msd.c` / `msd_upgrade.c`), this empty virtual UDISK exists for `private_scsi_cmd()` factory USB upgrade (`go_mask_usb_updata()` → `UBOOT1.00`), not user storage or battery telemetry.
      - **IF 1–3 (`MI_01`)**: Standard Windows UAC1 Audio (`usbaudio` / `wdma_usb.inf`, `EP 0x03 OUT 192B`, `EP 0x83 IN 96B`).
      - **IF 4 (`MI_04`)**: HID (`0x000C:0x0001`, `bcdHID = 0x0100`, `EP 0x82 IN / 0x02 OUT 16B`, 51B Consumer Control descriptor only — `In=3B, Out=0B, Feat=0B`; **zero `0xBC`, zero `0xFD`, zero `0xFF02`, zero Battery Usage Page**).
  - **Closure Verdict**: All 14 software-only experiments across `0600:036C` (2.4 GHz dongle), `05D6:000A` (Bluetooth), and `7018:8F20` (USB-C wired headset) are complete. Without physical hardware intervention, bootloader triggering, or an official OEM protocol/firmware package, no remaining pure-software method can extract 2.4 GHz battery percentage or charging state from `0600:036C`. Per `AGENTS.md`, `SystemCore` closes this device investigation with `battery_read = CapabilityState::Unknown` and `DataProvenance::Unavailable` (never fabricating or estimating battery values).

---

## 8. Unresolved Questions & Future Resumption Criteria

### 8.1 Unresolved Technical Questions

Unsuccessful host-side protocol probes do **not** prove that 2.4 GHz battery telemetry is physically impossible in hardware or firmware. The following questions remain explicitly open:

1. **2.4 GHz RF Link Content**: Does the headset's `BR28` firmware transmit battery voltage/percentage over the proprietary 2.4 GHz RF link to the dongle MCU at all, or is battery telemetry transmitted exclusively over Bluetooth HFP/BAS?
2. **Firmware Role of `MI_04` Reports `0xBC` and `0xFD`**: What internal firmware subsystem populates the volatile RAM buffer observed in `GET_REPORT(0xFD)` (`FD 13 7A EF 10 FF*16 00*11`) and the adjacent memory bytes leaked when `GET_REPORT(0xBC)` is queried with `wLength = 32` (`01 57 01 03 04 1B 01 06`)?
3. **OEM Command Handler on `MI_03` / `MI_04`**: Does `custom_hid_set_rx_hook()` on `MI_03` (`EP 0x04`) or `OUT` reports `0xBC`/`0xFD` on `MI_04` (`EP 0x02`) implement a non-public OEM framing protocol outside JieLi RCSP (`FE DC BA`) and `cfg_tool` (`5A AA A5`)?
4. **Factory UDISK Private SCSI Commands (`7018:8F20`)**: What exact vendor SCSI CDBs does `BR28` `UDISK` accept in wired mode, and are they restricted solely to `go_mask_usb_updata()`?

### 8.2 Conditions Under Which Investigation Should Resume

Do **not** repeat any of the 14 completed host-side experiments unless one or more of the following new evidence sources becomes available:

1. **Official OEM Software / Firmware Release**: A vendor companion utility, updated driver package, or `.ufw`/`.bin` firmware image specifically supporting `0600:036C` (or its verified SJK/GamePower ODM equivalent) is published, enabling offline static binary/disassembly analysis.
2. **Documented Community Protocol Capture**: Independent hardware researchers publish a verified USB capture or protocol specification for `0600:036C` (`0xBC`/`0xFD` or `MI_03`) showing live battery telemetry.
3. **Explicitly Approved Hardware-Assisted Firmware Extraction**: The hardware owner explicitly authorizes read-only physical extraction (e.g., JieLi `USB_KEY` `0x16EF` MaskROM entry into `UBOOT1.00` with `jl-uboot-tool`, or non-destructive 3.3V SOIC-8 SPI flash read after inspecting chip markings) followed by offline `pi32v2` firmware disassembly.

### 8.3 Reusable Platform Value Preserved in SystemCore

Although Gamepower ULTIMA 2.4 GHz battery telemetry remains `Unknown`/`Unavailable`, this investigation drove permanent, vendor-independent platform capabilities now integrated into SystemCore:

- Native Windows USB Hub IOCTL topology and descriptor inspection (`system-platform-windows::usb`, `system-discovery::usb`).
- Pure-Rust `LINKTYPE_USBPCAP` dissector with dynamic hotplug `VID:PID` address tracking and `USBD_STATUS` error-buffer filtering (`system-protocol::usbpcap`).
- Native `winusb.dll` overlapped direct USB transport (`system-platform-windows::winusb`, `system-transport::windows_winusb`).
- Controlled read-only HID probing, statistical byte/bit-delta comparison, and CRC candidate analysis (`system-protocol::research`, `system-diagnostics::research`).
