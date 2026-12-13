//! Hardware discovery engine, identity normalization, and device topology correlation.

pub mod usb;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use system_core::{
    BusType, DeviceFilter, DeviceIdentity, HardwareDiscoveryProvider, Result, VidPid,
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

/// Groups discovered devices by `container_id` (falling back to `VID:PID` or `instance_id`)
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
            .or_else(|| dev.vid_pid().map(|vp| vp.to_string()))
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
