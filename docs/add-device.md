# Adding a New Device to SystemCore

Ordinary device integrations MUST NOT modify `system-core`, `system-app`, `system-discovery`, `system-transport`, or `system-platform-windows`.

## Step 1: Discover & Export Sanitized Diagnostics
1. Launch SystemCore (or run `cargo run -- app discover`).
2. Select your device and run analysis.
3. Open **Diagnostics -> Sanitized Public Diagnostics** and copy the JSON (or run `cargo run -- app diagnostics --id <runtime_id>`).

## Step 2: Decide Between Declarative Profile vs Compiled Rust Adapter
- **Declarative JSON Profile** (`profiles/builtin/` or `%LOCALAPPDATA%\SystemCore\profiles\`):
  - Sufficient when the device uses standard BLE services (`0x180F` BAS, `0x180A` DIS, `0x1812` HOGP), standard Bluetooth Classic PnP telemetry, or matches an existing compiled adapter family.
  - Unsigned local profiles are restricted to presentation, layout, and standard read-only operations.
- **Compiled Rust `DeviceAdapter`**:
  - Required when a device needs new framing, checksums, handshake sequences, or verified manufacturer write semantics.
  - Start from `templates/adapter/minimal_keyboard_adapter.rs`.

## Step 3: Scaffold Safely
```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\new-device.ps1 `
  -DeviceId "vendor.model.ble" `
  -DisplayName "Vendor Model Keyboard" `
  -Transport bluetooth_le
```
Pass `-WithAdapter` only if new protocol semantics require a Rust adapter.

## Step 4: Add Negative & Positive Tests
Every new profile or adapter must test:
1. Positive match with sanitized fixture/fingerprint.
2. Wrong-transport rejection (e.g. USB profile must not match over BLE).
3. Same-name false match rejection without hardware/GATT signature.
4. Missing required service/feature rejection.
5. Malicious/oversized/privilege-escalating JSON rejection.

## Step 5: AI-Assisted Integration
Paste [AI_DEVICE_PROMPT.txt](../AI_DEVICE_PROMPT.txt) along with your **Sanitized Public Diagnostics** JSON into any coding assistant. Never share raw captures, MAC addresses, or serial numbers.
