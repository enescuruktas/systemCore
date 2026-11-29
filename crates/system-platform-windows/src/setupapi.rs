use crate::hid::inspect_hid_device_path;
use crate::raii::DeviceInfoSet;
use std::collections::HashSet;
use std::mem::size_of;
use system_core::device::{parse_interface_number_from_pnp_id, parse_vid_pid_from_pnp_id};
use system_core::{
    BluetoothDeviceInfo, BusType, Capability, CapabilityMap, CapabilityState, DeviceClass,
    DeviceIdentity, DriverInfo, Result, SystemCoreError, TelemetryValue,
};
use tracing::{debug, warn};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA, SetupDiEnumDeviceInfo,
    SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
    SetupDiGetDevicePropertyW,
};
use windows::Win32::Devices::HumanInterfaceDevice::HidD_GetHidGuid;
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_ContainerId, DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_DriverDesc,
    DEVPKEY_Device_DriverInfPath, DEVPKEY_Device_DriverProvider, DEVPKEY_Device_DriverVersion,
    DEVPKEY_Device_FriendlyName, DEVPKEY_Device_HardwareIds, DEVPKEY_Device_InstanceId,
    DEVPKEY_Device_Manufacturer, DEVPKEY_Device_Parent, DEVPKEY_Device_Service, DEVPROP_TYPE_BYTE,
    DEVPROP_TYPE_GUID, DEVPROP_TYPE_STRING, DEVPROP_TYPE_STRING_LIST, DEVPROPTYPE,
};
use windows::Win32::Foundation::{
    DEVPROPKEY, ERROR_INSUFFICIENT_BUFFER, ERROR_NO_MORE_ITEMS, GetLastError,
};
use windows::core::{GUID, PCWSTR};

/// Windows PnP Bluetooth Battery Level property:
/// `{104EA319-6EE2-4701-BD47-8DDBF425BBE5}`, pid 2 (`DEVPROP_TYPE_BYTE`, 0..=100).
const DEVPKEY_BLUETOOTH_BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};

/// Windows PnP Bluetooth Device Address property:
/// `{A92F26CA-EDA7-4B1D-9DB2-27B68AA5A2EB}`, pid 1.
const DEVPKEY_BLUETOOTH_DEVICE_ADDRESS: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0xa92f26ca_eda7_4b1d_9db2_27b68aa5a2eb),
    pid: 1,
};

/// Enumerates present USB PnP devices via SetupAPI (`USB` enumerator).
pub fn enumerate_usb_devices() -> Result<Vec<DeviceIdentity>> {
    enumerate_by_pnp_enumerator("USB", BusType::Usb, DeviceClass::UsbDevice)
}

/// Enumerates present Bluetooth devices across `BTH`, `BTHENUM`, and `BTHLE` PnP enumerators.
pub fn enumerate_bluetooth_devices() -> Result<Vec<DeviceIdentity>> {
    let mut results = Vec::new();
    let mut seen_ids = HashSet::new();

    for enumerator in ["BTH", "BTHENUM", "BTHLE"] {
        match enumerate_by_pnp_enumerator(
            enumerator,
            BusType::Bluetooth,
            DeviceClass::BluetoothDevice,
        ) {
            Ok(devices) => {
                for dev in devices {
                    if seen_ids.insert(dev.instance_id.clone()) {
                        results.push(dev);
                    }
                }
            }
            Err(err) => {
                debug!(
                    enumerator,
                    error = %err,
                    "Bluetooth PnP enumerator returned error or no devices"
                );
            }
        }
    }

    Ok(results)
}

/// Enumerates all present HID device interfaces via `HidD_GetHidGuid` + SetupAPI,
/// enriching each interface with Win32 `HidD_*` / `HidP_GetCaps` metadata.
pub fn enumerate_hid_interfaces() -> Result<Vec<DeviceIdentity>> {
    // SAFETY: `HidD_GetHidGuid` writes the Windows HID interface class GUID.
    let hid_guid = unsafe { HidD_GetHidGuid() };

    // SAFETY: Valid GUID pointer and standard SetupAPI flags.
    let raw_set = unsafe {
        SetupDiGetClassDevsW(
            Some(&hid_guid),
            PCWSTR::null(),
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    }
    .map_err(|e| SystemCoreError::PlatformError {
        operation: "SetupDiGetClassDevsW(HID)".to_string(),
        detail: e.to_string(),
    })?;
    let info_set = DeviceInfoSet::new(raw_set)?;

    let mut devices = Vec::new();
    let mut index: u32 = 0;

    loop {
        let mut iface_data = SP_DEVICE_INTERFACE_DATA {
            cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            ..Default::default()
        };

        // SAFETY: `info_set` is valid and `iface_data.cbSize` is initialized.
        let enum_res = unsafe {
            SetupDiEnumDeviceInterfaces(info_set.raw(), None, &hid_guid, index, &mut iface_data)
        };

        if let Err(err) = enum_res {
            // SAFETY: Reading Win32 thread-local last error.
            let last = unsafe { GetLastError() };
            if last == ERROR_NO_MORE_ITEMS {
                break;
            }
            warn!(index, error = %err, "SetupDiEnumDeviceInterfaces failed");
            break;
        }
        index += 1;

        let mut dev_info = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };

        let Some(device_path) =
            get_device_interface_path(&info_set, &iface_data, Some(&mut dev_info))
        else {
            continue;
        };

        let mut dev = build_device_identity_from_devinfo(
            &info_set,
            &dev_info,
            BusType::Hid,
            DeviceClass::HidInterface,
            Some(device_path.clone()),
        );

        let mi = parse_interface_number_from_pnp_id(&dev.instance_id).or_else(|| {
            dev.hardware_ids
                .iter()
                .find_map(|id| parse_interface_number_from_pnp_id(id))
        });

        match inspect_hid_device_path(&device_path, mi) {
            Ok(meta) => {
                dev.vid = Some(meta.vid);
                dev.pid = Some(meta.pid);
                if meta.manufacturer.is_some() {
                    dev.manufacturer = meta.manufacturer;
                }
                if meta.product.is_some() {
                    dev.product = meta.product;
                }
                if meta.serial_number.is_some() {
                    dev.serial_number = meta.serial_number;
                }

                let mut caps = CapabilityMap::new();
                caps.set(
                    Capability::HidDescriptorRead,
                    CapabilityState::supported_with("HidP_GetCaps available"),
                );
                if meta.interface_info.input_report_byte_length > 0 {
                    caps.set(
                        Capability::HidReportRead,
                        CapabilityState::supported_with(format!(
                            "InputReportByteLength={}",
                            meta.interface_info.input_report_byte_length
                        )),
                    );
                    caps.set(Capability::HidPassiveMonitor, CapabilityState::supported());
                } else {
                    caps.set(
                        Capability::HidReportRead,
                        CapabilityState::unsupported("InputReportByteLength is 0"),
                    );
                    caps.set(
                        Capability::HidPassiveMonitor,
                        CapabilityState::unsupported("InputReportByteLength is 0"),
                    );
                }
                if meta.interface_info.output_report_byte_length > 0 {
                    caps.set(
                        Capability::HidReportWrite,
                        CapabilityState::supported_with(format!(
                            "OutputReportByteLength={}",
                            meta.interface_info.output_report_byte_length
                        )),
                    );
                } else {
                    caps.set(
                        Capability::HidReportWrite,
                        CapabilityState::unsupported("OutputReportByteLength is 0"),
                    );
                }
                if meta.interface_info.feature_report_byte_length > 0 {
                    caps.set(
                        Capability::HidFeatureReport,
                        CapabilityState::supported_with(format!(
                            "FeatureReportByteLength={}",
                            meta.interface_info.feature_report_byte_length
                        )),
                    );
                } else {
                    caps.set(
                        Capability::HidFeatureReport,
                        CapabilityState::unsupported("FeatureReportByteLength is 0"),
                    );
                }

                dev.hid = Some(meta.interface_info);
                dev.capabilities.merge(caps);
            }
            Err(SystemCoreError::AccessDenied(reason)) => {
                dev.capabilities.set(
                    Capability::HidDescriptorRead,
                    CapabilityState::access_denied(reason.clone()),
                );
                dev.capabilities.set(
                    Capability::HidPassiveMonitor,
                    CapabilityState::access_denied(reason),
                );
            }
            Err(err) => {
                debug!(path = %device_path, error = %err, "HID metadata query failed");
            }
        }

        devices.push(dev);
    }

    Ok(devices)
}

fn enumerate_by_pnp_enumerator(
    enumerator: &str,
    bus_type: BusType,
    device_class: DeviceClass,
) -> Result<Vec<DeviceIdentity>> {
    let mut wide_enum: Vec<u16> = enumerator.encode_utf16().collect();
    wide_enum.push(0);

    // SAFETY: `wide_enum` is null-terminated UTF-16 and lives for the duration of the call.
    let raw_set = unsafe {
        SetupDiGetClassDevsW(
            None,
            PCWSTR::from_raw(wide_enum.as_ptr()),
            None,
            DIGCF_PRESENT | windows::Win32::Devices::DeviceAndDriverInstallation::DIGCF_ALLCLASSES,
        )
    }
    .map_err(|e| SystemCoreError::PlatformError {
        operation: format!("SetupDiGetClassDevsW({enumerator})"),
        detail: e.to_string(),
    })?;
    let info_set = DeviceInfoSet::new(raw_set)?;

    let mut devices = Vec::new();
    let mut index: u32 = 0;

    loop {
        let mut dev_info = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };

        // SAFETY: `info_set` is valid and `dev_info.cbSize` is initialized.
        let enum_res = unsafe { SetupDiEnumDeviceInfo(info_set.raw(), index, &mut dev_info) };
        if let Err(err) = enum_res {
            // SAFETY: Reading Win32 last error.
            let last = unsafe { GetLastError() };
            if last != ERROR_NO_MORE_ITEMS {
                warn!(
                    enumerator,
                    index,
                    error = %err,
                    "SetupDiEnumDeviceInfo failed unexpectedly"
                );
            }
            break;
        }
        index += 1;

        let dev = build_device_identity_from_devinfo(
            &info_set,
            &dev_info,
            bus_type,
            device_class.clone(),
            None,
        );
        devices.push(dev);
    }

    Ok(devices)
}

fn build_device_identity_from_devinfo(
    info_set: &DeviceInfoSet,
    dev_info: &SP_DEVINFO_DATA,
    bus_type: BusType,
    device_class: DeviceClass,
    device_path: Option<String>,
) -> DeviceIdentity {
    let instance_id = get_devprop_string(info_set, dev_info, &DEVPKEY_Device_InstanceId)
        .unwrap_or_else(|| "UNKNOWN_INSTANCE_ID".to_string());
    let friendly_name = get_devprop_string(info_set, dev_info, &DEVPKEY_Device_FriendlyName);
    let device_desc = get_devprop_string(info_set, dev_info, &DEVPKEY_Device_DeviceDesc);
    let manufacturer = get_devprop_string(info_set, dev_info, &DEVPKEY_Device_Manufacturer);
    let parent_instance_id = get_devprop_string(info_set, dev_info, &DEVPKEY_Device_Parent);
    let container_id = get_devprop_guid(info_set, dev_info, &DEVPKEY_Device_ContainerId);
    let hardware_ids = get_devprop_string_list(info_set, dev_info, &DEVPKEY_Device_HardwareIds);

    let driver = DriverInfo {
        description: get_devprop_string(info_set, dev_info, &DEVPKEY_Device_DriverDesc)
            .or_else(|| device_desc.clone()),
        provider: get_devprop_string(info_set, dev_info, &DEVPKEY_Device_DriverProvider),
        version: get_devprop_string(info_set, dev_info, &DEVPKEY_Device_DriverVersion),
        inf_name: get_devprop_string(info_set, dev_info, &DEVPKEY_Device_DriverInfPath),
        service: get_devprop_string(info_set, dev_info, &DEVPKEY_Device_Service),
    };

    let (mut vid, mut pid) = parse_vid_pid_from_pnp_id(&instance_id);
    if vid.is_none() || pid.is_none() {
        for hwid in &hardware_ids {
            let (hv, hp) = parse_vid_pid_from_pnp_id(hwid);
            if vid.is_none() {
                vid = hv;
            }
            if pid.is_none() {
                pid = hp;
            }
        }
    }

    let mut capabilities = CapabilityMap::new();
    let bluetooth = if bus_type == BusType::Bluetooth {
        let bt_address = get_devprop_string(info_set, dev_info, &DEVPKEY_BLUETOOTH_DEVICE_ADDRESS);
        let battery_percent = match get_devprop_byte(info_set, dev_info, &DEVPKEY_BLUETOOTH_BATTERY)
        {
            Some(pct) if pct <= 100 => {
                capabilities.set(
                    Capability::BatteryRead,
                    CapabilityState::supported_with("Windows PnP Bluetooth battery property"),
                );
                capabilities.set(Capability::BluetoothTelemetry, CapabilityState::supported());
                TelemetryValue::measured(pct, "Windows PnP DEVPKEY_Bluetooth_Battery")
            }
            _ => {
                capabilities.set(
                    Capability::BatteryRead,
                    CapabilityState::unknown(
                        "DEVPKEY_Bluetooth_Battery property not exposed on this PnP node",
                    ),
                );
                TelemetryValue::unavailable(
                    "DEVPKEY_Bluetooth_Battery not present on this Bluetooth PnP node",
                )
            }
        };

        Some(BluetoothDeviceInfo {
            address: bt_address,
            connected: None,
            battery_percent,
        })
    } else {
        None
    };

    DeviceIdentity {
        bus_type,
        device_class,
        vid,
        pid,
        manufacturer,
        product: friendly_name.clone().or(device_desc),
        friendly_name,
        serial_number: None,
        instance_id,
        device_path,
        parent_instance_id,
        container_id,
        hardware_ids,
        driver,
        hid: None,
        audio: None,
        bluetooth,
        matched_profile: None,
        capabilities,
    }
}

pub(crate) fn get_device_interface_path(
    info_set: &DeviceInfoSet,
    iface_data: &SP_DEVICE_INTERFACE_DATA,
    dev_info: Option<&mut SP_DEVINFO_DATA>,
) -> Option<String> {
    let mut required_size: u32 = 0;

    // SAFETY: First call queries required buffer size with null output pointer.
    let _ = unsafe {
        SetupDiGetDeviceInterfaceDetailW(
            info_set.raw(),
            iface_data,
            None,
            0,
            Some(&mut required_size),
            None,
        )
    };

    if required_size < size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 {
        return None;
    }

    // Allocate 4-byte aligned u32 buffer large enough to hold SP_DEVICE_INTERFACE_DETAIL_DATA_W + path.
    let u32_len = (required_size as usize).div_ceil(4) + 1;
    let mut buffer = vec![0u32; u32_len];
    let detail_ptr = buffer.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;

    // SAFETY: `buffer` is 4-byte aligned (`align_of::<u32>() >= align_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>()`)
    // and at least `required_size` bytes long.
    unsafe {
        (*detail_ptr).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
        let res = SetupDiGetDeviceInterfaceDetailW(
            info_set.raw(),
            iface_data,
            Some(detail_ptr),
            required_size,
            None,
            dev_info.map(|d| d as *mut SP_DEVINFO_DATA),
        );
        if res.is_err() {
            return None;
        }
        // `DevicePath` begins immediately after the 4-byte `cbSize` field (`buffer[1..]`).
        let mut wide = Vec::with_capacity((buffer.len().saturating_sub(1)) * 2);
        for &word in &buffer[1..] {
            let b = word.to_ne_bytes();
            let lo = u16::from_le_bytes([b[0], b[1]]);
            if lo == 0 {
                break;
            }
            wide.push(lo);
            let hi = u16::from_le_bytes([b[2], b[3]]);
            if hi == 0 {
                break;
            }
            wide.push(hi);
        }
        let path = String::from_utf16_lossy(&wide);
        if path.is_empty() { None } else { Some(path) }
    }
}

fn get_devprop_raw(
    info_set: &DeviceInfoSet,
    dev_info: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<(DEVPROPTYPE, Vec<u8>)> {
    let mut prop_type = DEVPROPTYPE(0);
    let mut required_size: u32 = 0;

    // SAFETY: Query buffer size first.
    let _ = unsafe {
        SetupDiGetDevicePropertyW(
            info_set.raw(),
            dev_info,
            key,
            &mut prop_type,
            None,
            Some(&mut required_size),
            0,
        )
    };

    // SAFETY: Inspect Win32 last error to ensure property exists.
    let last = unsafe { GetLastError() };
    if required_size == 0 || (last != ERROR_INSUFFICIENT_BUFFER && last.0 != 0) {
        return None;
    }

    let mut buffer = vec![0u8; required_size as usize];
    // SAFETY: Buffer is allocated to exact `required_size`.
    let res = unsafe {
        SetupDiGetDevicePropertyW(
            info_set.raw(),
            dev_info,
            key,
            &mut prop_type,
            Some(&mut buffer),
            Some(&mut required_size),
            0,
        )
    };
    if res.is_ok() {
        buffer.truncate(required_size as usize);
        Some((prop_type, buffer))
    } else {
        None
    }
}

pub(crate) fn get_devprop_string(
    info_set: &DeviceInfoSet,
    dev_info: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<String> {
    let (prop_type, bytes) = get_devprop_raw(info_set, dev_info, key)?;
    if prop_type != DEVPROP_TYPE_STRING {
        return None;
    }
    let wide: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    let nul_pos = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    let s = String::from_utf16_lossy(&wide[..nul_pos])
        .trim()
        .to_string();
    if s.is_empty() { None } else { Some(s) }
}

fn get_devprop_string_list(
    info_set: &DeviceInfoSet,
    dev_info: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Vec<String> {
    let Some((prop_type, bytes)) = get_devprop_raw(info_set, dev_info, key) else {
        return Vec::new();
    };
    if prop_type != DEVPROP_TYPE_STRING_LIST {
        return Vec::new();
    }
    let wide: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    wide.split(|&c| c == 0)
        .filter(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

fn get_devprop_byte(
    info_set: &DeviceInfoSet,
    dev_info: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<u8> {
    let (prop_type, bytes) = get_devprop_raw(info_set, dev_info, key)?;
    if prop_type == DEVPROP_TYPE_BYTE && !bytes.is_empty() {
        Some(bytes[0])
    } else {
        None
    }
}

fn get_devprop_guid(
    info_set: &DeviceInfoSet,
    dev_info: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<String> {
    let (prop_type, bytes) = get_devprop_raw(info_set, dev_info, key)?;
    if prop_type != DEVPROP_TYPE_GUID || bytes.len() < 16 {
        return None;
    }
    let d1 = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let d2 = u16::from_le_bytes([bytes[4], bytes[5]]);
    let d3 = u16::from_le_bytes([bytes[6], bytes[7]]);
    Some(format!(
        "{{{d1:08X}-{d2:04X}-{d3:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    ))
}
