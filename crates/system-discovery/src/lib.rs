//! Hardware discovery engine, identity normalization, and device topology correlation.

pub mod candidates;
pub mod usb;

pub use candidates::{
    BackendAudioEndpoint, BackendDeviceHandle, CorrelatedCandidate, DeviceCandidate,
    DiscoveredBluetoothRecord, EndpointSummary, RawDiscoverySnapshot, SubsystemDiscoveryError,
    correlate_candidates, normalize_container_id,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use system_core::{
    BusType, DeviceFilter, DeviceIdentity, HardwareDiscoveryProvider, Result, VidPid,
    current_utc_rfc3339, sha256_hex,
};
use system_devices::DeviceRegistry;
#[cfg(windows)]
pub use system_platform_windows::{
    AudioLevels, CpuLoadSample, CpuLoadSampler, WasapiLoopbackCapture,
};
use tracing::{debug, warn};
pub use usb::discover_usb_topology;

/// Real Windows hardware discovery provider backed by SetupAPI, Win32 HID, and Core Audio.
pub struct WindowsHardwareDiscovery {
    registry: DeviceRegistry,
}

impl Default for WindowsHardwareDiscovery {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsHardwareDiscovery {
    pub fn new() -> Self {
        Self {
            registry: DeviceRegistry::with_builtin_profiles(),
        }
    }

    pub fn with_registry(registry: DeviceRegistry) -> Self {
        Self { registry }
    }

    pub fn registry(&self) -> &DeviceRegistry {
        &self.registry
    }

    /// Discovers devices for a single bus/subsystem without running unrelated enumerators.
    pub fn discover_bus(&self, bus: BusType) -> Result<Vec<DeviceIdentity>> {
        let mut devices = match bus {
            BusType::Usb => system_platform_windows::enumerate_usb_devices()?,
            BusType::Hid => system_platform_windows::enumerate_hid_interfaces()?,
            BusType::Audio => system_platform_windows::enumerate_audio_endpoints()?,
            BusType::Bluetooth => system_platform_windows::enumerate_bluetooth_devices()?,
            BusType::PnpOther | BusType::Unknown => Vec::new(),
        };

        self.registry.enrich_all(&mut devices);
        Ok(devices)
    }

    /// Collects unenriched raw PnP + WinRT Bluetooth inventory without invoking `DeviceRegistry`
    /// and without sending any manufacturer-specific packets or GATT reads.
    pub fn discover_raw_snapshot(
        &self,
        include_unpaired_bt: bool,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> RawDiscoverySnapshot {
        let mut devices = Vec::new();
        let mut subsystem_errors = Vec::new();

        for (label, bus) in [
            ("USB", BusType::Usb),
            ("HID", BusType::Hid),
            ("Audio", BusType::Audio),
            ("BluetoothPnP", BusType::Bluetooth),
        ] {
            let res = match bus {
                BusType::Usb => system_platform_windows::enumerate_usb_devices(),
                BusType::Hid => system_platform_windows::enumerate_hid_interfaces(),
                BusType::Audio => system_platform_windows::enumerate_audio_endpoints(),
                BusType::Bluetooth => system_platform_windows::enumerate_bluetooth_devices(),
                BusType::PnpOther | BusType::Unknown => Ok(Vec::new()),
            };
            match res {
                Ok(mut list) => devices.append(&mut list),
                Err(err) => subsystem_errors.push(SubsystemDiscoveryError {
                    subsystem: label.to_string(),
                    message: err.to_string(),
                }),
            }
        }

        #[cfg(windows)]
        let bluetooth_radio_state =
            system_platform_windows::query_bluetooth_radio_state(timeout, cancel);
        #[cfg(not(windows))]
        let bluetooth_radio_state = BluetoothRadioState::Unknown;

        #[cfg(windows)]
        let bluetooth_records = match system_platform_windows::enumerate_winrt_bluetooth_devices(
            include_unpaired_bt,
            timeout,
            cancel,
        ) {
            Ok(recs) => recs
                .into_iter()
                .map(|r| DiscoveredBluetoothRecord {
                    winrt_id: r.winrt_id,
                    name: r.name,
                    transport: r.transport,
                    paired: r.paired,
                    can_pair: r.can_pair,
                    connected: r.connected,
                    container_id: r.container_id,
                    address_hash: r.address_hint.map(|a| sha256_hex(a.as_bytes())),
                    is_keyboard_candidate: r.is_keyboard_candidate,
                    keyboard_evidence: r.keyboard_evidence,
                })
                .collect(),
            Err(err) => {
                subsystem_errors.push(SubsystemDiscoveryError {
                    subsystem: "BluetoothWinRT".to_string(),
                    message: err.to_string(),
                });
                Vec::new()
            }
        };
        #[cfg(not(windows))]
        let bluetooth_records = Vec::new();

        RawDiscoverySnapshot {
            devices,
            bluetooth_radio_state,
            bluetooth_records,
            subsystem_errors,
            discovered_at_utc: current_utc_rfc3339(),
        }
    }
}

impl HardwareDiscoveryProvider for WindowsHardwareDiscovery {
    fn discover_all(&self) -> Result<Vec<DeviceIdentity>> {
        let mut all = Vec::new();

        for (label, bus) in [
            ("USB", BusType::Usb),
            ("HID", BusType::Hid),
            ("Audio", BusType::Audio),
            ("Bluetooth", BusType::Bluetooth),
        ] {
            match self.discover_bus(bus) {
                Ok(mut list) => {
                    debug!(
                        subsystem = label,
                        count = list.len(),
                        "Enumerated subsystem"
                    );
                    all.append(&mut list);
                }
                Err(err) => {
                    warn!(subsystem = label, error = %err, "Subsystem enumeration failed");
                }
            }
        }

        Ok(all)
    }

    fn discover_filtered(&self, filter: &DeviceFilter) -> Result<Vec<DeviceIdentity>> {
        let devices = if let Some(bus) = filter.bus_type {
            self.discover_bus(bus)?
        } else {
            self.discover_all()?
        };
        Ok(devices.into_iter().filter(|d| filter.matches(d)).collect())
    }
}

/// Correlated topology view grouping related PnP, USB, HID, and Audio nodes for one physical device.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceTopologyGroup {
    pub group_key: String,
    pub vid_pid: Option<VidPid>,
    pub matched_profile: Option<String>,
    pub profile_notes: Vec<String>,
    pub devices: Vec<DeviceIdentity>,
}

/// Groups discovered devices by `container_id` (falling back to `parent_instance_id` or
/// `instance_id`, never collapsing distinct physical devices solely by `VID:PID`)
/// to expose composite device topology across USB, HID, Audio, and Bluetooth layers.
pub fn correlate_topology(
    devices: Vec<DeviceIdentity>,
    registry: &DeviceRegistry,
) -> Vec<DeviceTopologyGroup> {
    let mut groups: BTreeMap<String, Vec<DeviceIdentity>> = BTreeMap::new();

    for dev in devices {
        let key = dev
            .container_id
            .clone()
            .or_else(|| dev.parent_instance_id.clone())
            .unwrap_or_else(|| dev.instance_id.clone());
        groups.entry(key).or_default().push(dev);
    }

    groups
        .into_iter()
        .map(|(group_key, devices)| {
            let vid_pid = devices.iter().find_map(DeviceIdentity::vid_pid);
            let matched_profile = devices.iter().find_map(|d| d.matched_profile.clone());
            let profile_notes = devices
                .iter()
                .find_map(|d| {
                    let notes = registry.diagnostic_notes(d);
                    if notes.is_empty() { None } else { Some(notes) }
                })
                .unwrap_or_default();

            DeviceTopologyGroup {
                group_key,
                vid_pid,
                matched_profile,
                profile_notes,
                devices,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use system_core::{CapabilityMap, DeviceClass, DriverInfo};

    #[test]
    fn correlates_composite_usb_and_hid_devices_by_container_id() {
        let reg = DeviceRegistry::with_builtin_profiles();
        let container = Some("{11111111-2222-3333-4444-555555555555}".to_string());

        let mut usb = DeviceIdentity {
            bus_type: BusType::Usb,
            device_class: DeviceClass::UsbDevice,
            vid: Some(0x0600),
            pid: Some(0x036C),
            manufacturer: Some("THI Headphone".into()),
            product: Some("ULTIMA_2.4G".into()),
            friendly_name: None,
            serial_number: None,
            instance_id: r"USB\VID_0600&PID_036C\0".into(),
            device_path: None,
            parent_instance_id: None,
            container_id: container.clone(),
            hardware_ids: vec![],
            driver: DriverInfo::default(),
            hid: None,
            audio: None,
            bluetooth: None,
            matched_profile: None,
            capabilities: CapabilityMap::new(),
        };
        let mut hid = usb.clone();
        hid.bus_type = BusType::Hid;
        hid.device_class = DeviceClass::HidInterface;
        hid.instance_id = r"HID\VID_0600&PID_036C&MI_03\0".into();

        reg.enrich_device(&mut usb);
        reg.enrich_device(&mut hid);

        let groups = correlate_topology(vec![usb, hid], &reg);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].devices.len(), 2);
        assert_eq!(
            groups[0].matched_profile.as_deref(),
            Some("gamepower.ultima.wireless")
        );
        assert!(!groups[0].profile_notes.is_empty());
    }
}
