use system_core::{
    BusType, Capability, CapabilityMap, CapabilityState, DeviceIdentity, DeviceProfile,
};

/// USB 2.4 GHz Wireless Receiver Vendor ID (`THI Headphone` / C-Media `FH842`).
pub const ULTIMA_USB_VID: u16 = 0x0600;
/// USB 2.4 GHz Wireless Receiver Product ID (`ULTIMA_2.4G`).
pub const ULTIMA_USB_PID: u16 = 0x036C;
/// Bluetooth mode Vendor ID (`ULTIMA_BT`, Zhuhai JieLi SIG Company ID).
pub const ULTIMA_BT_VID: u16 = 0x05D6;
/// Bluetooth mode Product ID (`ULTIMA_BT`).
pub const ULTIMA_BT_PID: u16 = 0x000A;
/// USB-C wired mode Vendor ID (`Jieli Technology` / `BR28`).
pub const ULTIMA_WIRED_VID: u16 = 0x7018;
/// USB-C wired mode Product ID (`ULTIMA_WR`).
pub const ULTIMA_WIRED_PID: u16 = 0x8F20;

/// Verified device intelligence profile for the Gamepower ULTIMA Wireless headset.
pub struct GamepowerUltimaProfile;

impl GamepowerUltimaProfile {
    pub fn is_24g_receiver(device: &DeviceIdentity) -> bool {
        device.vid == Some(ULTIMA_USB_VID) && device.pid == Some(ULTIMA_USB_PID)
    }

    pub fn is_wired_mode(device: &DeviceIdentity) -> bool {
        device.vid == Some(ULTIMA_WIRED_VID) && device.pid == Some(ULTIMA_WIRED_PID)
    }

    pub fn is_bluetooth_mode(device: &DeviceIdentity) -> bool {
        if device.vid == Some(ULTIMA_BT_VID) && device.pid == Some(ULTIMA_BT_PID) {
            return true;
        }
        if device.bus_type == BusType::Bluetooth {
            let name = device.display_name().to_ascii_uppercase();
            return name.contains("ULTIMA_BT");
        }
        false
    }
}

impl DeviceProfile for GamepowerUltimaProfile {
    fn profile_id(&self) -> &'static str {
        "gamepower.ultima.wireless"
    }

    fn display_name(&self) -> &'static str {
        "Gamepower ULTIMA Wireless"
    }

    fn matches(&self, device: &DeviceIdentity) -> bool {
        Self::is_24g_receiver(device)
            || Self::is_bluetooth_mode(device)
            || Self::is_wired_mode(device)
    }

    fn evaluate_capabilities(&self, device: &DeviceIdentity) -> CapabilityMap {
        let mut caps = CapabilityMap::new();

        if Self::is_24g_receiver(device) {
            // Strictly enforce evidence-based battery policy: never claim support or fake a value.
            caps.set(
                Capability::BatteryRead,
                CapabilityState::unknown(
                    "No verified 2.4 GHz USB battery protocol: 84s USBPcap capture (power/link/charge), WinUSB EP0/pipe probes, JieLi RCSP/cfg_tool checks, and XearONE/CmDevite RE yielded no battery telemetry",
                ),
            );
            caps.set(
                Capability::UsbRawDescriptorRead,
                CapabilityState::supported_with(
                    "Verbatim wire HID descriptors verified via USBPcap & WinUSB (IF3=34B JieLi custom_hid.c; IF4=99B wire vs 136B HIDAPI, reports 0x03/0xBC/0xFD); usbhub3 IOCTL 0x22 returns Win32 error 31",
                ),
            );
            caps.set(
                Capability::FirmwareInfo,
                CapabilityState::unknown(
                    "CmFirmwareUpdateSDK does not support 0600:036C; FH842 vendor EP0 probes STALL; JieLi RCSP and cfg_tool do not respond on MI_03",
                ),
            );

            if let Some(hid) = &device.hid {
                if hid.usage_page == 0xFF02 && hid.usage == 0x0002 {
                    caps.set(
                        Capability::HidFeatureReport,
                        CapabilityState::unsupported(
                            "Interface 3 (0xFF02:0x0002) declares FeatureReportByteLength=0",
                        ),
                    );
                } else if hid.usage_page == 0x000C && hid.usage == 0x0001 {
                    caps.set(
                        Capability::HidReportRead,
                        CapabilityState::supported_with(
                            "Interface 4 (0x000C:0x0001) exposes reports 0x03, 0xBC, 0xFD",
                        ),
                    );
                }
            }
        } else if Self::is_wired_mode(device) {
            caps.set(
                Capability::BatteryRead,
                CapabilityState::unsupported(
                    "Wired USB-C mode (7018:8F20 ULTIMA_WR) exposes Consumer Control HID only (51B descriptor, no vendor or battery reports)",
                ),
            );
            caps.set(
                Capability::FirmwareInfo,
                CapabilityState::supported_with(
                    "Identified Zhuhai JieLi BR28 silicon via USBSTOR\\DISK&VEN_BR28&PROD_UDISK&REV_1.00",
                ),
            );
        } else if Self::is_bluetooth_mode(device) {
            let has_measured_bt_battery = device
                .bluetooth
                .as_ref()
                .is_some_and(|bt| bt.battery_percent.is_measured());

            if has_measured_bt_battery {
                caps.set(
                    Capability::BatteryRead,
                    CapabilityState::supported_with(
                        "Measured via Windows Bluetooth PnP battery property",
                    ),
                );
            } else {
                caps.set(
                    Capability::BatteryRead,
                    CapabilityState::unknown(
                        "Bluetooth mode supports OS battery reporting when connected; property not present on this PnP node",
                    ),
                );
            }
        }

        caps
    }

    fn diagnostic_notes(&self, device: &DeviceIdentity) -> Vec<String> {
        let mut notes = Vec::new();
        if Self::is_24g_receiver(device) {
            notes.push(
                "Target: Gamepower ULTIMA Wireless 2.4 GHz USB Receiver (VID 0x0600, PID 0x036C, Driver FH842 / C-Media; JieLi BR28 transceiver)."
                    .to_string(),
            );
            notes.push(
                "Battery Policy: 2.4 GHz battery telemetry is UNKNOWN / UNAVAILABLE (software-only investigation closed). SystemCore never fabricates or estimates battery percentage."
                    .to_string(),
            );
            notes.push(
                "Verified Wire HID Interfaces: IF 3 (34B JieLi custom_hid.c, 0xFF02:0x0002, EP 0x84/0x04 64B, RCSP/cfg_tool silent); IF 4 (99B wire vs 136B HIDAPI, 0x000C:0x0001, EP 0x82/0x02 16B, Reports 0x03/3B, 0xBC/16B, 0xFD/32B)."
                    .to_string(),
            );
            notes.push(
                "Safety: Read-only diagnostics only. Do not send unverified output/firmware commands without explicit protocol evidence."
                    .to_string(),
            );
        } else if Self::is_wired_mode(device) {
            notes.push(
                "Target: Gamepower ULTIMA Wireless USB-C Wired Mode (ULTIMA_WR, VID 0x7018, PID 0x8F20; Zhuhai JieLi BR28)."
                    .to_string(),
            );
            notes.push(
                "Interfaces: IF 0 empty BR28 virtual UDISK (factory upgrade stub), IF 1-3 UAC1 Audio, IF 4 51B Consumer Control HID only (no battery report)."
                    .to_string(),
            );
        } else if Self::is_bluetooth_mode(device) {
            notes.push(
                "Target: Gamepower ULTIMA Wireless Bluetooth Mode (ULTIMA_BT, VID 0x05D6, PID 0x000A; JL_HFP / JL_A2DP)."
                    .to_string(),
            );
            notes.push(
                "Dual-Mode Constraint: Bluetooth and 2.4 GHz modes cannot operate simultaneously."
                    .to_string(),
            );
        }
        notes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use system_core::{CapabilityMap, DeviceClass, DriverInfo, HidInterfaceInfo};

    #[test]
    fn ultima_24g_battery_capability_is_unknown_never_fake_supported() {
        let profile = GamepowerUltimaProfile;
        let dev = DeviceIdentity {
            bus_type: BusType::Hid,
            device_class: DeviceClass::HidInterface,
            vid: Some(0x0600),
            pid: Some(0x036C),
            manufacturer: Some("THI Headphone".into()),
            product: Some("ULTIMA_2.4G".into()),
            friendly_name: None,
            serial_number: None,
            instance_id: r"HID\VID_0600&PID_036C&MI_03\0".into(),
            device_path: None,
            parent_instance_id: None,
            container_id: None,
            hardware_ids: vec![],
            driver: DriverInfo::default(),
            hid: Some(HidInterfaceInfo {
                usage_page: 0xFF02,
                usage: 0x0002,
                interface_number: Some(3),
                input_report_byte_length: 65,
                output_report_byte_length: 65,
                feature_report_byte_length: 0,
                ..Default::default()
            }),
            audio: None,
            bluetooth: None,
            matched_profile: None,
            capabilities: CapabilityMap::new(),
        };

        assert!(profile.matches(&dev));
        let caps = profile.evaluate_capabilities(&dev);
        assert!(matches!(
            caps.get(&Capability::BatteryRead),
            CapabilityState::Unknown { .. }
        ));
        assert!(matches!(
            caps.get(&Capability::HidFeatureReport),
            CapabilityState::Unsupported { .. }
        ));
    }

    #[test]
    fn generic_jieli_bluetooth_device_does_not_false_match_ultima() {
        let profile = GamepowerUltimaProfile;
        let unrelated = DeviceIdentity {
            bus_type: BusType::Bluetooth,
            device_class: DeviceClass::BluetoothDevice,
            vid: Some(0x1234),
            pid: Some(0x9999),
            manufacturer: None,
            product: Some("JL_HFP Generic Earbuds".into()),
            friendly_name: Some("JL_HFP Generic Earbuds".into()),
            serial_number: None,
            instance_id: r"BTHENUM\DEV_112233445566".into(),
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
        };
        assert!(!profile.matches(&unrelated));
    }
}
