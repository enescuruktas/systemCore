# Third-Party Notices

SystemCore is dual-licensed under `MIT OR Apache-2.0`.

Before public binary distribution, regenerate exact transitive dependency notices from:
- `Cargo.lock`
- `apps/aula-desktop/src-tauri/Cargo.lock`
- `apps/aula-desktop/package-lock.json`

## Runtime & Build Dependencies
- Rust ecosystem crates (`windows` [MIT/Apache-2.0], `serde`, `serde_json`, `thiserror`, `time`, `tracing`, `clap`, `hidapi` [MIT binding / upstream HIDAPI license options])
- Tauri v2 (`tauri`, `wry`, `tao`) [MIT/Apache-2.0]
- Frontend packages (`react`, `react-dom`, `lucide-react`, `@tauri-apps/api`) [MIT/ISC]

## Protocol Specification & Permissively Licensed References
Zero GPL-licensed code or tables were copied into SystemCore. Protocol implementations are independent Rust implementations referencing:
- **Logitech HID++ 2.0 Specifications (`Logitech/cpg-docs`)**: https://github.com/Logitech/cpg-docs — Public protocol documentation referenced for `0x0000`, `0x0001`, `0x0003`, `0x0005`, `0x1004`, `0x1814`, `0x1815`, `0x1B04`, `0x2201`, `0x40A0`, `0x40A2`, `0x40A3`, `0x4521`, `0x4531`.
- **AULA Wireless 20-byte `0x13` Candidate Framing**:
  - `whiskey00/lumen75` (MIT License): https://github.com/whiskey00/lumen75
  - `bakiakyol/aula-f75-hub` (MIT License): https://github.com/bakiakyol/aula-f75-hub
  Used strictly for offline read-only packet framing/checksum research; F75 model layouts and write opcodes are not carried over to F87 Pro.
