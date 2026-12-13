# SystemCore — AULA F87 / F87 Pro Desktop Controller (`apps/aula-desktop`)

Independently runnable **Tauri v2 + React + TypeScript** desktop application powered by `crates/system-device-aula`.

## Prerequisites (Windows 10/11 x64)

- Rust toolchain (Edition 2024) + Visual Studio C++ Build Tools
- Node.js >= 20 and npm
- Microsoft Edge WebView2 Runtime (pre-installed on Windows 11)

## Run & Build (from `apps/aula-desktop`)

```powershell
# 1. Install frontend packages (outside root Cargo workspace)
npm install

# 2. Launch desktop app in development mode
npm run tauri dev

# 3. Build production installer / executable
npm run tauri build
```

## Safety Model

- **Read-Only Default**: Launches in `ConnectedReadOnly` mode; zero HID writes occur until explicitly unlocked and backed by hardware-verified protocol evidence.
- **No Raw HID Access from UI**: TypeScript communicates solely through typed `#[tauri::command]` endpoints backed by `system-device-aula`.
- **Transparent Capability & Provenance Badges**: Unverified features remain disabled (`Unknown`/`Unsupported`) and unavailable metrics stay `Unavailable`.
