use crate::aula_f87::AulaKeyboardProfile;
use crate::gamepower_ultima::GamepowerUltimaProfile;
use crate::matcher::ProtocolCatalog;
use crate::profile_schema::ProtocolProfile;
use system_core::{
    CapabilityState, DeviceFingerprint, DeviceIdentity, DeviceProfile, ProtocolMatchResult, Result,
};

/// Registry of known hardware profiles.
///
/// Follows the Open/Closed Principle: new profiles register dynamically without
/// modifying discovery, transport, or existing device implementations.
pub struct DeviceRegistry {
    profiles: Vec<Box<dyn DeviceProfile>>,
    catalog: ProtocolCatalog,
}

impl Default for DeviceRegistry {
    fn default() -> Self {
        Self::with_builtin_profiles()
    }
}

impl DeviceRegistry {
    pub fn empty() -> Self {
        Self {
            profiles: Vec::new(),
            catalog: ProtocolCatalog::empty(),
        }
    }

    pub fn with_builtin_profiles() -> Self {
        let mut registry = Self {
            profiles: Vec::new(),
            catalog: ProtocolCatalog::with_builtin_profiles(),
        };
        registry.register(Box::new(GamepowerUltimaProfile));
        registry.register(Box::new(AulaKeyboardProfile));
        registry
    }

    pub fn catalog(&self) -> &ProtocolCatalog {
        &self.catalog
    }

    pub fn catalog_mut(&mut self) -> &mut ProtocolCatalog {
        &mut self.catalog
    }

    pub fn register_local_protocol_profile(&mut self, profile: ProtocolProfile) -> Result<()> {
        self.catalog.register_local_profile(profile)
    }

    pub fn remove_local_protocol_profile(&mut self, profile_id: &str) -> bool {
        self.catalog.remove_local_profile(profile_id)
    }

    pub fn match_fingerprint(&self, fp: &DeviceFingerprint) -> ProtocolMatchResult {
        self.catalog.match_fingerprint(fp)
    }

    pub fn register(&mut self, profile: Box<dyn DeviceProfile>) {
        self.profiles.push(profile);
    }

    pub fn match_profile(&self, device: &DeviceIdentity) -> Option<&dyn DeviceProfile> {
        self.profiles
            .iter()
            .find(|p| p.matches(device))
            .map(Box::as_ref)
    }

    /// Enriches a discovered device with matched profile metadata and capabilities,
    /// preserving any runtime `AccessDenied` states discovered by the platform layer.
    pub fn enrich_device(&self, device: &mut DeviceIdentity) {
        let Some(profile) = self.match_profile(device) else {
            return;
        };

        device.matched_profile = Some(profile.profile_id().to_string());
        let profile_caps = profile.evaluate_capabilities(device);

        for (cap, state) in profile_caps.entries() {
            let existing = device.capabilities.get(cap);
            if matches!(existing, CapabilityState::AccessDenied { .. }) {
                continue;
            }
            device.capabilities.set(cap.clone(), state.clone());
        }
    }

    pub fn enrich_all(&self, devices: &mut [DeviceIdentity]) {
        for dev in devices {
            self.enrich_device(dev);
        }
    }

    pub fn diagnostic_notes(&self, device: &DeviceIdentity) -> Vec<String> {
        self.match_profile(device)
            .map(|p| p.diagnostic_notes(device))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use system_core::{BusType, Capability, CapabilityMap, DeviceClass, DriverInfo};

    struct DummyTestProfile;

    impl DeviceProfile for DummyTestProfile {
        fn profile_id(&self) -> &'static str {
            "test.dummy"
        }

        fn display_name(&self) -> &'static str {
            "Dummy Test Device"
        }

        fn matches(&self, device: &DeviceIdentity) -> bool {
            device.vid == Some(0x1234) && device.pid == Some(0x5678)
        }

        fn evaluate_capabilities(&self, _device: &DeviceIdentity) -> CapabilityMap {
            let mut m = CapabilityMap::new();
            m.set(Capability::RgbControl, CapabilityState::supported());
            m
        }

        fn diagnostic_notes(&self, _device: &DeviceIdentity) -> Vec<String> {
            vec!["Dummy test note".to_string()]
        }
    }

    #[test]
    fn adding_new_profile_does_not_affect_existing_profiles() {
        let mut reg = DeviceRegistry::with_builtin_profiles();
        reg.register(Box::new(DummyTestProfile));

        let mut dummy = DeviceIdentity {
            bus_type: BusType::Usb,
            device_class: DeviceClass::UsbDevice,
            vid: Some(0x1234),
            pid: Some(0x5678),
            manufacturer: None,
            product: None,
            friendly_name: None,
            serial_number: None,
            instance_id: r"USB\VID_1234&PID_5678\0".to_string(),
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

        reg.enrich_device(&mut dummy);
        assert_eq!(dummy.matched_profile.as_deref(), Some("test.dummy"));
        assert!(dummy.capabilities.is_supported(&Capability::RgbControl));
    }
}
