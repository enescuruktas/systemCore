# Protocol & Physical Hardware Verification Guide

## Evidence Tiers
SystemCore strictly separates four evidence levels:
1. **Unknown**: No matching signature; only passive discovery and standard OS reads are permitted.
2. **Candidate**: Partial hints (e.g. name or VID/PID family) without full protocol proof.
3. **Matched**: Deterministic catalog match on transport, interfaces, VID/PID, HID usage/report lengths, or GATT UUIDs. **Does NOT authorize writes.**
4. **Verified**: Active session verification succeeded for the exact physical target and transport (e.g. AULA `0x82` F87 Pro fingerprint).

## Physical Hardware Acceptance Scenarios

### Scenario 1: Wired AULA F87 Pro (`258A:010C`, USB)
- Passive discovery detects `258A:010C` without issuing unsolicited `0x82` writes during global scan.
- Selecting and analyzing verifies `0x82` fingerprint, enables read-only state readback, and unlocks Lighting / Key Config / Macros / Power only after explicit user unlock and per-action confirmation.
- Reversible write + readback + backup restore leaves `0x84`, `0x8A`, `0x83`, `0x85`, `0x86` intact.

### Scenario 2: Bluetooth Classic Keyboard
- Discovered via WinRT Classic selector (`BluetoothDevice::GetDeviceSelectorFromPairingState`), separate from BLE.
- Standard PnP battery (`DEVPKEY_Bluetooth_Battery`) and Class of Device (`Peripheral/Keyboard`) reported with explicit `Measured` or `Unavailable` provenance.
- Typing input remains uninterrupted; unverified vendor controls stay locked.

### Scenario 3: Bluetooth LE Keyboard
- Discovered via WinRT BLE selector (`BluetoothLEDevice::GetDeviceSelectorFromPairingState`).
- Selected-device GATT inspection reads only allowlisted standard services (`0x180F/0x2A19` BAS, `0x180A` DIS excluding `0x2A25` Serial, `0x1812` HOGP metadata).
- Local profile & binding saved under `%LOCALAPPDATA%\SystemCore\`; reconnect restores selection with writes locked; typing input remains uninterrupted.

### Scenario 4: Multiple Identical Physical Devices
- Two identical units remain separate `DeviceCandidate` entries (`duplicate_model_group_size > 1`), never merged by VID/PID or name.
- Ambiguous targets keep write authorization locked and display user disambiguation guidance.
