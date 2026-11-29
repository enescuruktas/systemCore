use system_core::{Result, UsbPortDeviceInfo, UsbTopologySnapshot};
use system_platform_windows::{enumerate_usb_topology_raw, try_get_raw_hid_report_descriptor};
use system_protocol::parse_usb_configuration_descriptor;
use tracing::debug;

/// Discovers the full Windows USB host controller -> hub -> port -> descriptor topology,
/// parses configuration/interface/HID/endpoint trees, and attempts raw wire HID Report Descriptor
/// (`0x22`) retrieval per HID interface.
pub fn discover_usb_topology(vid: Option<u16>, pid: Option<u16>) -> Result<UsbTopologySnapshot> {
    let raw = enumerate_usb_topology_raw()?;
    let mut devices = Vec::with_capacity(raw.devices.len());

    for rdev in raw.devices {
        if let Some(v) = vid
            && rdev.device_descriptor.vid != v
        {
            continue;
        }
        if let Some(p) = pid
            && rdev.device_descriptor.pid != p
        {
            continue;
        }

        let mut configurations = Vec::new();
        let mut ioctl_notes = rdev.ioctl_notes;
        let mut raw_hid_descriptor_attempts = Vec::new();

        for (idx, cfg_bytes) in rdev.raw_configuration_descriptors.iter().enumerate() {
            match parse_usb_configuration_descriptor(cfg_bytes) {
                Ok(parsed_cfg) => {
                    for iface in &parsed_cfg.interfaces {
                        if iface.interface_class == 0x03 {
                            let expected_len = iface
                                .hid_descriptor
                                .as_ref()
                                .and_then(|h| h.report_descriptor_wire_length());
                            let attempt = try_get_raw_hid_report_descriptor(
                                &rdev.hub_path,
                                rdev.port_number,
                                iface.interface_number,
                                expected_len,
                            );
                            raw_hid_descriptor_attempts.push(attempt);
                        }
                    }
                    configurations.push(parsed_cfg);
                }
                Err(err) => {
                    debug!(
                        vid = rdev.device_descriptor.vid,
                        pid = rdev.device_descriptor.pid,
                        cfg = idx,
                        error = %err,
                        "Failed to parse USB configuration descriptor"
                    );
                    ioctl_notes.push(format!("Config #{idx} parse error: {err}"));
                }
            }
        }

        devices.push(UsbPortDeviceInfo {
            hub_instance_id: rdev.hub_instance_id,
            hub_path: rdev.hub_path,
            is_root_hub: rdev.is_root_hub,
            port_number: rdev.port_number,
            connection_status: rdev.connection_status,
            device_address: rdev.device_address,
            speed: rdev.speed,
            is_hub: rdev.is_hub,
            current_configuration_value: rdev.current_configuration_value,
            number_of_open_pipes: rdev.number_of_open_pipes,
            driver_key_name: rdev.driver_key_name,
            supported_usb_protocols: rdev.supported_usb_protocols,
            device_descriptor: rdev.device_descriptor,
            manufacturer_string: rdev.manufacturer_string,
            product_string: rdev.product_string,
            serial_number_string: rdev.serial_number_string,
            configurations,
            open_pipes: rdev.open_pipes,
            raw_hid_descriptor_attempts,
            ioctl_notes,
        });
    }

    Ok(UsbTopologySnapshot {
        host_controllers: raw.host_controllers,
        hubs: raw.hubs,
        devices,
    })
}
