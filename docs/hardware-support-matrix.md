# SystemCore Hardware Support Matrix

> Separation of verification levels:
> - **Synthetic Verification**: Automated mock-transport tests in CI/offline suite.
> - **Physical Verification**: Live end-to-end validation on real Windows 11 hardware.
> - **Limitations**: Exact transport, firmware, or OS boundaries.

| Manufacturer | Model | Hardware Revision | Connection Mode | Protocol Family | Operation | Access | Effect | Evidence Source | Synthetic Verification | Physical Verification | Limitations |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Logitech | Pebble Keys 2 K380s (`Y-R0091`) | Any | Bluetooth LE (`046D:B377`) | Logitech HID++ 2.0 (`0xFF43`) | Discovery, Battery (`0x1004`), Firmware (`0x0003`) | Read | Read-Only | Logitech `cpg-docs`, Solaar #3116 | PASS | Pending user hardware test | No RGB hardware on device |
| Logitech | Pebble Keys 2 K380s (`Y-R0091`) | Any | Bluetooth LE (`046D:B377`) | Logitech HID++ 2.0 (`0x40A3`) | Fn Lock / Fn Inversion | Read/Write | Persistent (plan-bound) | Logitech `cpg-docs` | PASS | Pending user hardware test | Requires unlocked control session + confirmation |
| Logitech | Pebble Keys 2 K380s (`Y-R0091`) | Any | Bluetooth LE (`046D:B377`) | Logitech HID++ 2.0 (`0x1814`/`0x1815`, `0x4531`, `0x4521`) | Easy-Switch, OS Layout, Disable Keys | Read/Write | Temporary / Persistent | Logitech `cpg-docs` | PASS | Pending user hardware test | Cannot run if Logi Options+ locks HID++ TLC |
| Logitech | Pebble Keys 2 K380s (`Y-R0091`) | Any | Bluetooth LE (`046D:B377`) | Logitech HID++ 2.0 (`0x1B04`) | Shortcut Customization (Divert) & Reset | Read/Write | Software-Level | Logitech `cpg-docs` | PASS | Pending user hardware test | Software diversion only; not onboard macro memory |
| Logitech | Logi Bolt Paired Peripherals | Any | 2.4 GHz Receiver (`046D:C548`) | Logitech HID++ 2.0 (`0xFF00`, slots `1..=6`) | Slot Enumeration, Battery, Fn Lock, DPI | Read/Write | Slot-Isolated | Logitech `cpg-docs` | PASS | Pending user hardware test | Never broadcasts writes; requires paired slot |
| Logitech | HID++ 2.0 Mice (e.g. G502 / MX) | Any | USB Wired / Receiver | Logitech HID++ 2.0 (`0x2201`) | Sensor DPI Read & Stage Selection | Read/Write | Temporary | Logitech `cpg-docs` | PASS | Pending user hardware test | Only enabled when `0x2201` is reported |
| AULA | F87 Pro | `258A:010C` | USB Wired | AULA Wired 520B (`0x06`) | RGB, Per-Key, Side Light, Keymap, Fn, Macros, Sleep, Debounce, Backup/Restore, Audio/CPU Sync | Read/Write | Temporary / Persistent | Live hardware & protocol capture | PASS | Verified on reference unit | Wired mode only |
| AULA | F87 Pro | `3554:FA07` | Bluetooth LE | Standard BAS (`0x180F`) / DIS (`0x180A`) + Offline `0x13` Candidate Parser | Discovery, PnP/BAS Battery, HID Metadata | Read-Only | Read-Only | Live BLE inspection + `lumen75`/`aula-f75-hub` (MIT) | PASS | Discovery & PnP battery verified | Vendor BLE writes locked (F75 opcodes unverified for F87 Pro) |
| AULA | F87 Pro | `3554:FA09` | 2.4 GHz Receiver | Offline `0x13` Candidate Parser | Discovery, Metadata | Read-Only | Read-Only | `aula-f87-rgb` / `aula-f75-hub` | PASS | Pending receiver test | Vendor 2.4 GHz writes locked until verified |
| Gamepower | ULTIMA | Any | USB Wired / 2.4 GHz / Bluetooth | Windows Core Audio (`IAudioEndpointVolume`) | Output Volume, Mic Volume, Mute, Read-Back | Read/Write | Temporary | Windows Core Audio API | PASS | Pending user hardware test | No fabricated EQ, DSP, sidetone, or receiver battery |
| Any | Windows Dynamic Lighting Devices | Any | USB / Wireless / Bluetooth | Windows `LampArray` (`Windows.Devices.Lights`) | Static Color, Brightness, Breathe/Wave, Audio-Reactive | Read/Write | Temporary (Foreground) | Microsoft `LampArray` API | PASS | Pending LampArray hardware | Stops on ownership loss or disconnect |
