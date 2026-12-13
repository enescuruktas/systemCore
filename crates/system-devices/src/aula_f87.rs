use system_core::{Capability, CapabilityMap, CapabilityState, DeviceIdentity, DeviceProfile};

/// USB Wired Vendor ID for SinoWealth / BY Tech candidate keyboard (`258A:010C`).
pub const AULA_WIRED_VID: u16 = 0x258A;
/// USB Wired Product ID shared across AULA F87 / F87 Pro / F75 and other SinoWealth keyboards.
pub const AULA_WIRED_PID: u16 = 0x010C;

/// USB 2.4 GHz Receiver Vendor ID reported by community sources for AULA F87 Pro (`3554:FA09`).
pub const AULA_RF_24G_VID: u16 = 0x3554;
/// USB 2.4 GHz Receiver Product ID for AULA wireless keyboards (`3554:FA09`).
/// Note: `3554:F58A` (`VXE NordicMouse 1K Dongle`) must NOT be matched as AULA.
pub const AULA_RF_24G_PID: u16 = 0xFA09;

/// Read-only device intelligence profile for AULA F87 / F87 Pro keyboards.
///
/// Strictly separates verified descriptor observations from unverified protocol
/// commands and never writes to hardware.
pub struct AulaKeyboardProfile;

impl AulaKeyboardProfile {
    pub fn is_wired_candidate(device: &DeviceIdentity) -> bool {
        device.vid == Some(AULA_WIRED_VID) && device.pid == Some(AULA_WIRED_PID)
    }

    pub fn is_24g_receiver_candidate(device: &DeviceIdentity) -> bool {
        device.vid == Some(AULA_RF_24G_VID) && device.pid == Some(AULA_RF_24G_PID)
    }
}

impl DeviceProfile for AulaKeyboardProfile {
    fn profile_id(&self) -> &'static str {
        "aula.f87.series.candidate"
    }

    fn display_name(&self) -> &'static str {
        "AULA F87 / F87 Pro Candidate (SinoWealth 258A:010C)"
    }

    fn matches(&self, device: &DeviceIdentity) -> bool {
        Self::is_wired_candidate(device) || Self::is_24g_receiver_candidate(device)
    }

    fn evaluate_capabilities(&self, device: &DeviceIdentity) -> CapabilityMap {
        let mut caps = CapabilityMap::new();

        if Self::is_wired_candidate(device) {
            caps.set(
                Capability::UsbRawDescriptorRead,
                CapabilityState::supported_with(
                    "Verified USB wire HID descriptors: IF0=67B boot keyboard, IF1=240B 7-TLC vendor/composite",
                ),
            );
            caps.set(
                Capability::FirmwareInfo,
                CapabilityState::unknown(
                    "Shared SinoWealth 258A:010C VID:PID (BY Tech / Gaming Keyboard); exact F87 vs F87 Pro model and firmware query command unverified",
                ),
            );
            caps.set(
                Capability::BatteryRead,
                CapabilityState::unknown(
                    "No verified USB wired battery telemetry; base F87 wired variants have no battery",
                ),
            );
            caps.set(
                Capability::RgbControl,
                CapabilityState::unknown(
                    "Vendor Feature channels COL05 (6B) and COL06 (520B) verified; RGB opcodes await local USBPcap verification",
                ),
            );

            if let Some(hid) = &device.hid
                && hid.interface_number == Some(1)
                && hid.usage_page == 0xFF00
                && hid.usage == 0x0001
            {
                match hid.feature_report_byte_length {
                    6 => {
                        caps.set(
                            Capability::HidFeatureReport,
                            CapabilityState::supported_with(
                                "MI_01 COL05 vendor command channel (Report ID 0x05, 6B Feature)",
                            ),
                        );
                    }
                    520 => {
                        caps.set(
                            Capability::HidFeatureReport,
                            CapabilityState::supported_with(
                                "MI_01 COL06 vendor data channel (Report ID 0x06, 520B Feature)",
                            ),
                        );
                    }
                    _ => {}
                }
            }
        } else if Self::is_24g_receiver_candidate(device) {
            caps.set(
                Capability::BatteryRead,
                CapabilityState::unknown(
                    "2.4 GHz receiver (3554:FA09) battery protocol unverified locally",
                ),
            );
            caps.set(
                Capability::RgbControl,
                CapabilityState::unknown(
                    "2.4 GHz receiver (3554:FA09) lighting protocol unverified locally",
                ),
            );
            caps.set(
                Capability::FirmwareInfo,
                CapabilityState::unknown(
                    "2.4 GHz receiver (3554:FA09) firmware info unverified locally",
                ),
            );
        }

        caps
    }

    fn diagnostic_notes(&self, device: &DeviceIdentity) -> Vec<String> {
        let mut notes = Vec::new();
        if Self::is_wired_candidate(device) {
            notes.push(
                "Candidate: SinoWealth / BY Tech USB Wired Keyboard (258A:010C). Shared VID:PID across AULA F87, F87 Pro, F75, and OEM boards."
                    .to_string(),
            );
            notes.push(
                "Multi-TLC Warning: MI_01 exposes COL03 (In 4B), COL05 (Feat 6B, ID 0x05), and COL06 (In 8B / Feat 520B, ID 0x06) all under UsagePage 0xFF00:0x0001."
                    .to_string(),
            );
            notes.push(
                "Safety: Read-only inspection only until Phase 2 USBPcap evidence confirms exact model, opcodes, and checksums."
                    .to_string(),
            );
        } else if Self::is_24g_receiver_candidate(device) {
            notes.push(
                "Candidate: AULA 2.4 GHz Wireless Receiver (3554:FA09). Separate framing from 258A:010C wired 520B Feature Reports."
                    .to_string(),
            );
        }
        notes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use system_core::{BusType, DeviceClass, DriverInfo, HidInterfaceInfo};

    fn make_device(vid: u16, pid: u16, product: &str) -> DeviceIdentity {
        DeviceIdentity {
            bus_type: BusType::Hid,
            device_class: DeviceClass::HidInterface,
            vid: Some(vid),
            pid: Some(pid),
            manufacturer: Some("BY Tech".into()),
            product: Some(product.into()),
            friendly_name: None,
            serial_number: None,
            instance_id: format!(r"HID\VID_{vid:04X}&PID_{pid:04X}&MI_01\0"),
            device_path: None,
            parent_instance_id: None,
            container_id: None,
            hardware_ids: vec![],
            driver: DriverInfo::default(),
            hid: None,
            audio: None,
            bluetooth: None,
            matched_profile: None,
            capabilities: CapabilityMap::new(),
        }
    }

    #[test]
    fn matches_wired_candidate_and_rejects_unrelated_compx_mouse() {
        let profile = AulaKeyboardProfile;
        let mut wired_col06 = make_device(0x258A, 0x010C, "Gaming Keyboard");
        wired_col06.hid = Some(HidInterfaceInfo {
            usage_page: 0xFF00,
            usage: 0x0001,
            interface_number: Some(1),
            input_report_byte_length: 8,
            output_report_byte_length: 0,
            feature_report_byte_length: 520,
            ..Default::default()
        });

        assert!(profile.matches(&wired_col06));
        let caps = profile.evaluate_capabilities(&wired_col06);
        assert!(caps.is_supported(&Capability::HidFeatureReport));
        assert!(matches!(
            caps.get(&Capability::RgbControl),
            CapabilityState::Unknown { .. }
        ));
        assert!(matches!(
            caps.get(&Capability::BatteryRead),
            CapabilityState::Unknown { .. }
        ));

        let vxe_mouse = make_device(0x3554, 0xF58A, "VXE NordicMouse 1K Dongle");
        assert!(!profile.matches(&vxe_mouse));
    }
}
