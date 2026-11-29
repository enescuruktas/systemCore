use crate::raii::{DeviceInfoSet, SafeHandle};
use crate::setupapi::{get_device_interface_path, get_devprop_string};
use std::ffi::c_void;
use std::mem::{offset_of, size_of};
use system_core::{
    DescriptorSource, Result, SystemCoreError, UsbDeviceDescriptorInfo, UsbEndpointDescriptorInfo,
    UsbEndpointDirection, UsbHostControllerInfo, UsbHubInfo, UsbRawHidDescriptorAttempt, UsbSpeed,
    UsbTransferType,
};
use tracing::{debug, warn};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA, SP_DEVINFO_DATA,
    SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_FriendlyName, DEVPKEY_Device_InstanceId,
};
use windows::Win32::Devices::Usb::{
    GUID_DEVINTERFACE_USB_HOST_CONTROLLER, GUID_DEVINTERFACE_USB_HUB,
    IOCTL_USB_GET_DESCRIPTOR_FROM_NODE_CONNECTION, IOCTL_USB_GET_NODE_CONNECTION_DRIVERKEY_NAME,
    IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX, IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX_V2,
    IOCTL_USB_GET_NODE_INFORMATION, IOCTL_USB_GET_ROOT_HUB_NAME, USB_DESCRIPTOR_REQUEST,
    USB_NODE_CONNECTION_DRIVERKEY_NAME, USB_NODE_CONNECTION_INFORMATION_EX,
    USB_NODE_CONNECTION_INFORMATION_EX_V2, USB_NODE_INFORMATION, USB_PIPE_INFO, UsbHub,
};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_NO_MORE_ITEMS, GENERIC_READ, GENERIC_WRITE, GetLastError,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::core::{GUID, PCWSTR};

const USB_CONFIGURATION_DESCRIPTOR_TYPE: u8 = 0x02;
const USB_STRING_DESCRIPTOR_TYPE: u8 = 0x03;
const USB_HID_REPORT_DESCRIPTOR_TYPE: u8 = 0x22;

/// Raw USB port connection details retrieved via Windows USB Hub IOCTLs,
/// prior to configuration descriptor tree parsing in higher layers.
#[derive(Debug, Clone)]
pub struct RawUsbPortDevice {
    pub hub_instance_id: String,
    pub hub_path: String,
    pub is_root_hub: bool,
    pub port_number: u32,
    pub connection_status: String,
    pub device_address: u16,
    pub speed: UsbSpeed,
    pub is_hub: bool,
    pub current_configuration_value: u8,
    pub number_of_open_pipes: u32,
    pub driver_key_name: Option<String>,
    pub supported_usb_protocols: Vec<String>,
    pub device_descriptor: UsbDeviceDescriptorInfo,
    pub manufacturer_string: Option<String>,
    pub product_string: Option<String>,
    pub serial_number_string: Option<String>,
    pub raw_configuration_descriptors: Vec<Vec<u8>>,
    pub open_pipes: Vec<UsbEndpointDescriptorInfo>,
    pub ioctl_notes: Vec<String>,
}

/// Raw host USB topology snapshot returned by the Windows platform layer.
#[derive(Debug, Clone, Default)]
pub struct RawUsbTopology {
    pub host_controllers: Vec<UsbHostControllerInfo>,
    pub hubs: Vec<UsbHubInfo>,
    pub devices: Vec<RawUsbPortDevice>,
}

/// Enumerates Windows USB host controllers, hubs, ports, descriptors, and endpoints
/// using SetupAPI and documented USB Hub IOCTLs.
pub fn enumerate_usb_topology_raw() -> Result<RawUsbTopology> {
    let host_controllers = enumerate_host_controllers()?;
    let (hubs, devices) = enumerate_hubs_and_ports()?;

    Ok(RawUsbTopology {
        host_controllers,
        hubs,
        devices,
    })
}

/// Attempts to read a raw wire-level HID Report Descriptor (`0x22`) directly from a USB hub port
/// via `IOCTL_USB_GET_DESCRIPTOR_FROM_NODE_CONNECTION`.
///
/// Explicitly reports Windows USB hub stack errors rather than faking success.
pub fn try_get_raw_hid_report_descriptor(
    hub_path: &str,
    port_number: u32,
    interface_number: u8,
    expected_wire_length: Option<u16>,
) -> UsbRawHidDescriptorAttempt {
    let request_len = expected_wire_length.unwrap_or(256).clamp(16, 4096);
    let handle = match open_usb_device_handle(hub_path) {
        Ok(h) => h,
        Err(err) => {
            return UsbRawHidDescriptorAttempt {
                interface_number,
                expected_wire_length,
                succeeded: false,
                source: DescriptorSource::Unavailable,
                raw_hex: None,
                raw_bytes: None,
                error: Some(format!("Failed to open USB hub handle: {err}")),
            };
        }
    };

    // Standard HID class GET_DESCRIPTOR(Report=0x22) setup packet:
    // bmRequest = 0x81 (Device-to-Host | Standard | Interface), bRequest = 0x06 (GET_DESCRIPTOR),
    // wValue = (0x22 << 8) | 0, wIndex = interface_number.
    match get_descriptor_from_port(
        &handle,
        port_number,
        0x81,
        0x06,
        u16::from(USB_HID_REPORT_DESCRIPTOR_TYPE) << 8,
        u16::from(interface_number),
        request_len,
    ) {
        Ok(bytes) if !bytes.is_empty() => {
            let hex = bytes
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join(" ");
            UsbRawHidDescriptorAttempt {
                interface_number,
                expected_wire_length,
                succeeded: true,
                source: DescriptorSource::UsbRawDescriptor,
                raw_hex: Some(hex),
                raw_bytes: Some(bytes),
                error: None,
            }
        }
        Ok(_) => UsbRawHidDescriptorAttempt {
            interface_number,
            expected_wire_length,
            succeeded: false,
            source: DescriptorSource::Unavailable,
            raw_hex: None,
            raw_bytes: None,
            error: Some(
                "IOCTL_USB_GET_DESCRIPTOR_FROM_NODE_CONNECTION returned 0 bytes for HID Report Descriptor (0x22)"
                    .to_string(),
            ),
        },
        Err(err) => UsbRawHidDescriptorAttempt {
            interface_number,
            expected_wire_length,
            succeeded: false,
            source: DescriptorSource::Unavailable,
            raw_hex: None,
            raw_bytes: None,
            error: Some(format!(
                "USB hub stack rejected raw HID Report Descriptor (0x22) IOCTL: {err}"
            )),
        },
    }
}

fn enumerate_host_controllers() -> Result<Vec<UsbHostControllerInfo>> {
    let entries = enumerate_interface_paths(&GUID_DEVINTERFACE_USB_HOST_CONTROLLER)?;
    let mut controllers = Vec::with_capacity(entries.len());

    for (instance_id, device_path, description) in entries {
        let root_hub_name = open_usb_device_handle(&device_path)
            .ok()
            .and_then(|h| query_root_hub_name(&h));
        controllers.push(UsbHostControllerInfo {
            instance_id,
            device_path,
            description,
            root_hub_name,
        });
    }

    Ok(controllers)
}

fn enumerate_hubs_and_ports() -> Result<(Vec<UsbHubInfo>, Vec<RawUsbPortDevice>)> {
    let entries = enumerate_interface_paths(&GUID_DEVINTERFACE_USB_HUB)?;
    let mut hubs = Vec::with_capacity(entries.len());
    let mut devices = Vec::new();

    for (instance_id, device_path, description) in entries {
        let is_root_hub = instance_id.to_ascii_uppercase().contains("ROOT_HUB");
        let handle = match open_usb_device_handle(&device_path) {
            Ok(h) => h,
            Err(err) => {
                hubs.push(UsbHubInfo {
                    instance_id,
                    device_path,
                    description,
                    is_root_hub,
                    port_count: 0,
                    access_error: Some(err.to_string()),
                });
                continue;
            }
        };

        let port_count = match query_hub_port_count(&handle) {
            Ok(n) => n,
            Err(err) => {
                hubs.push(UsbHubInfo {
                    instance_id,
                    device_path,
                    description,
                    is_root_hub,
                    port_count: 0,
                    access_error: Some(err.to_string()),
                });
                continue;
            }
        };

        hubs.push(UsbHubInfo {
            instance_id: instance_id.clone(),
            device_path: device_path.clone(),
            description,
            is_root_hub,
            port_count,
            access_error: None,
        });

        for port in 1..=u32::from(port_count) {
            match query_port_connection(&handle, &instance_id, &device_path, is_root_hub, port) {
                Ok(Some(dev)) => devices.push(dev),
                Ok(None) => {}
                Err(err) => {
                    debug!(hub = %instance_id, port, error = %err, "USB port query failed");
                }
            }
        }
    }

    Ok((hubs, devices))
}

fn open_usb_device_handle(device_path: &str) -> Result<SafeHandle> {
    let mut wide: Vec<u16> = device_path.encode_utf16().collect();
    wide.push(0);

    // USB hub IOCTLs typically require GENERIC_WRITE (or GENERIC_READ | GENERIC_WRITE).
    // Fall back to GENERIC_READ if write access is denied.
    for access in [
        GENERIC_READ.0 | GENERIC_WRITE.0,
        GENERIC_WRITE.0,
        GENERIC_READ.0,
    ] {
        // SAFETY: `wide` is null-terminated UTF-16 and lives across the Win32 call.
        let res = unsafe {
            CreateFileW(
                PCWSTR::from_raw(wide.as_ptr()),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        };
        if let Ok(h) = res {
            return SafeHandle::new(h);
        }
    }

    // SAFETY: Reading Win32 thread-local last error.
    let err = unsafe { GetLastError() };
    if err == ERROR_ACCESS_DENIED {
        Err(SystemCoreError::AccessDenied(format!(
            "CreateFileW(USB hub) denied (Win32 error {})",
            err.0
        )))
    } else {
        Err(SystemCoreError::PlatformError {
            operation: "CreateFileW(USB hub)".to_string(),
            detail: format!("Win32 error {}", err.0),
        })
    }
}

fn query_root_hub_name(handle: &SafeHandle) -> Option<String> {
    let mut buf = vec![0u32; 260];
    let mut returned: u32 = 0;

    // SAFETY: `buf` is 4-byte aligned and sized for `USB_ROOT_HUB_NAME` (`ActualLength: u32` + UTF-16).
    let ok = unsafe {
        DeviceIoControl(
            handle.raw(),
            IOCTL_USB_GET_ROOT_HUB_NAME,
            None,
            0,
            Some(buf.as_mut_ptr() as *mut c_void),
            (buf.len() * 4) as u32,
            Some(&mut returned),
            None,
        )
    };
    if ok.is_err() || returned < 6 {
        return None;
    }
    extract_utf16_after_u32_header(&buf, 1)
}

fn query_hub_port_count(handle: &SafeHandle) -> Result<u8> {
    let mut info = USB_NODE_INFORMATION::default();
    let mut returned: u32 = 0;

    // SAFETY: `info` is valid writable `USB_NODE_INFORMATION` for `IOCTL_USB_GET_NODE_INFORMATION`.
    unsafe {
        DeviceIoControl(
            handle.raw(),
            IOCTL_USB_GET_NODE_INFORMATION,
            Some(&info as *const _ as *const c_void),
            size_of::<USB_NODE_INFORMATION>() as u32,
            Some(&mut info as *mut _ as *mut c_void),
            size_of::<USB_NODE_INFORMATION>() as u32,
            Some(&mut returned),
            None,
        )
    }
    .map_err(|e| SystemCoreError::PlatformError {
        operation: "IOCTL_USB_GET_NODE_INFORMATION".to_string(),
        detail: e.to_string(),
    })?;

    let node_type = info.NodeType;
    if node_type != UsbHub {
        return Err(SystemCoreError::PlatformError {
            operation: "IOCTL_USB_GET_NODE_INFORMATION".to_string(),
            detail: format!("Expected UsbHub node type, got {node_type:?}"),
        });
    }

    // SAFETY: Verified `info.NodeType == UsbHub` above, so `HubInformation` union member is active.
    let ports = unsafe { info.u.HubInformation.HubDescriptor.bNumberOfPorts };
    Ok(ports)
}

fn query_port_connection(
    handle: &SafeHandle,
    hub_instance_id: &str,
    hub_path: &str,
    is_root_hub: bool,
    port_number: u32,
) -> Result<Option<RawUsbPortDevice>> {
    // Allocate buffer for USB_NODE_CONNECTION_INFORMATION_EX + up to 32 open pipes.
    let pipe_slots = 32usize;
    let byte_size =
        size_of::<USB_NODE_CONNECTION_INFORMATION_EX>() + pipe_slots * size_of::<USB_PIPE_INFO>();
    let mut raw_buf = vec![0u8; byte_size];

    // Write `ConnectionIndex` at offset 0 (packed struct).
    raw_buf[0..4].copy_from_slice(&port_number.to_le_bytes());

    let mut returned: u32 = 0;
    // SAFETY: `raw_buf` is large enough for `USB_NODE_CONNECTION_INFORMATION_EX` and `pipe_slots` pipes.
    unsafe {
        DeviceIoControl(
            handle.raw(),
            IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX,
            Some(raw_buf.as_ptr() as *const c_void),
            raw_buf.len() as u32,
            Some(raw_buf.as_mut_ptr() as *mut c_void),
            raw_buf.len() as u32,
            Some(&mut returned),
            None,
        )
    }
    .map_err(|e| SystemCoreError::PlatformError {
        operation: "IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX".to_string(),
        detail: e.to_string(),
    })?;

    if (returned as usize)
        < size_of::<USB_NODE_CONNECTION_INFORMATION_EX>() - size_of::<USB_PIPE_INFO>()
    {
        return Ok(None);
    }

    // SAFETY: Reading packed `USB_NODE_CONNECTION_INFORMATION_EX` via `read_unaligned`.
    let conn: USB_NODE_CONNECTION_INFORMATION_EX =
        unsafe { (raw_buf.as_ptr() as *const USB_NODE_CONNECTION_INFORMATION_EX).read_unaligned() };

    let status_code = conn.ConnectionStatus.0;
    // 0 = NoDeviceConnected
    if status_code == 0 {
        return Ok(None);
    }

    let connection_status = format_connection_status(status_code).to_string();
    let dd = conn.DeviceDescriptor;
    let device_descriptor = UsbDeviceDescriptorInfo {
        bcd_usb: dd.bcdUSB,
        device_class: dd.bDeviceClass,
        device_subclass: dd.bDeviceSubClass,
        device_protocol: dd.bDeviceProtocol,
        max_packet_size_0: dd.bMaxPacketSize0,
        vid: dd.idVendor,
        pid: dd.idProduct,
        bcd_device: dd.bcdDevice,
        i_manufacturer: dd.iManufacturer,
        i_product: dd.iProduct,
        i_serial_number: dd.iSerialNumber,
        num_configurations: dd.bNumConfigurations,
    };

    let mut speed = match conn.Speed {
        0 => UsbSpeed::LowSpeed,
        1 => UsbSpeed::FullSpeed,
        2 => UsbSpeed::HighSpeed,
        3 => UsbSpeed::SuperSpeed,
        other => UsbSpeed::Unknown(other),
    };

    let mut ioctl_notes = Vec::new();
    let mut supported_usb_protocols = Vec::new();

    // Query EX_V2 for USB 3.x / SuperSpeedPlus capabilities
    match query_port_connection_v2(handle, port_number) {
        Ok((protocols, is_ssp)) => {
            supported_usb_protocols = protocols;
            if is_ssp {
                speed = UsbSpeed::SuperSpeedPlus;
            }
        }
        Err(err) => {
            ioctl_notes.push(format!("EX_V2 unavailable: {err}"));
        }
    }

    let driver_key_name = query_driver_key_name(handle, port_number);

    // Extract open pipes from PipeList, strictly bounded by kernel-returned byte count.
    let returned_bytes = (returned as usize).min(raw_buf.len());
    let num_pipes = conn.NumberOfOpenPipes;
    let pipe_base = offset_of!(USB_NODE_CONNECTION_INFORMATION_EX, PipeList);
    let mut open_pipes = Vec::new();
    for i in 0..usize::try_from(num_pipes).unwrap_or(0).min(pipe_slots) {
        let pipe_off = pipe_base + i * size_of::<USB_PIPE_INFO>();
        if pipe_off + size_of::<USB_PIPE_INFO>() > returned_bytes {
            break;
        }
        // SAFETY: Bounds verified and read via `read_unaligned` for packed struct.
        let pipe: USB_PIPE_INFO =
            unsafe { (raw_buf.as_ptr().add(pipe_off) as *const USB_PIPE_INFO).read_unaligned() };
        let ep = pipe.EndpointDescriptor;
        let addr = ep.bEndpointAddress;
        let attrs = ep.bmAttributes;
        let max_pkt = ep.wMaxPacketSize;
        open_pipes.push(UsbEndpointDescriptorInfo {
            endpoint_address: addr,
            endpoint_number: addr & 0x0F,
            direction: if (addr & 0x80) != 0 {
                UsbEndpointDirection::In
            } else {
                UsbEndpointDirection::Out
            },
            transfer_type: match attrs & 0x03 {
                0 => UsbTransferType::Control,
                1 => UsbTransferType::Isochronous,
                2 => UsbTransferType::Bulk,
                _ => UsbTransferType::Interrupt,
            },
            bm_attributes: attrs,
            max_packet_size: max_pkt,
            interval: ep.bInterval,
        });
    }

    // Read USB String Descriptors (using Language ID from String Descriptor 0, default 0x0409)
    let lang_id = query_string_lang_id(handle, port_number).unwrap_or(0x0409);
    let manufacturer_string = if dd.iManufacturer > 0 {
        query_usb_string(handle, port_number, dd.iManufacturer, lang_id)
    } else {
        None
    };
    let product_string = if dd.iProduct > 0 {
        query_usb_string(handle, port_number, dd.iProduct, lang_id)
    } else {
        None
    };
    let serial_number_string = if dd.iSerialNumber > 0 {
        query_usb_string(handle, port_number, dd.iSerialNumber, lang_id)
    } else {
        None
    };

    // Read Configuration Descriptor(s) directly from USB hub IOCTL
    let mut raw_configuration_descriptors = Vec::new();
    let cfg_count = dd.bNumConfigurations.clamp(1, 4);
    for cfg_idx in 0..cfg_count {
        match query_configuration_descriptor(handle, port_number, cfg_idx) {
            Ok(bytes) => raw_configuration_descriptors.push(bytes),
            Err(err) => {
                ioctl_notes.push(format!("Config descriptor #{cfg_idx} failed: {err}"));
            }
        }
    }

    Ok(Some(RawUsbPortDevice {
        hub_instance_id: hub_instance_id.to_string(),
        hub_path: hub_path.to_string(),
        is_root_hub,
        port_number,
        connection_status,
        device_address: conn.DeviceAddress,
        speed,
        is_hub: conn.DeviceIsHub,
        current_configuration_value: conn.CurrentConfigurationValue,
        number_of_open_pipes: num_pipes,
        driver_key_name,
        supported_usb_protocols,
        device_descriptor,
        manufacturer_string,
        product_string,
        serial_number_string,
        raw_configuration_descriptors,
        open_pipes,
        ioctl_notes,
    }))
}

fn query_port_connection_v2(handle: &SafeHandle, port_number: u32) -> Result<(Vec<String>, bool)> {
    let mut v2 = USB_NODE_CONNECTION_INFORMATION_EX_V2 {
        ConnectionIndex: port_number,
        Length: size_of::<USB_NODE_CONNECTION_INFORMATION_EX_V2>() as u32,
        ..Default::default()
    };
    // Request all protocol bits (Usb110 | Usb200 | Usb300 = 0x07).
    v2.SupportedUsbProtocols.ul = 0x07;

    let mut returned: u32 = 0;
    // SAFETY: `v2` is valid for `IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX_V2`.
    unsafe {
        DeviceIoControl(
            handle.raw(),
            IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX_V2,
            Some(&v2 as *const _ as *const c_void),
            size_of::<USB_NODE_CONNECTION_INFORMATION_EX_V2>() as u32,
            Some(&mut v2 as *mut _ as *mut c_void),
            size_of::<USB_NODE_CONNECTION_INFORMATION_EX_V2>() as u32,
            Some(&mut returned),
            None,
        )
    }
    .map_err(|e| SystemCoreError::PlatformError {
        operation: "IOCTL_USB_GET_NODE_CONNECTION_INFORMATION_EX_V2".to_string(),
        detail: e.to_string(),
    })?;

    // SAFETY: Reading `ul` union member directly (copying from packed struct).
    let proto_bits = unsafe { v2.SupportedUsbProtocols.ul };
    let flag_bits = unsafe { v2.Flags.ul };

    let mut protocols = Vec::new();
    if (proto_bits & 0x01) != 0 {
        protocols.push("USB 1.1".to_string());
    }
    if (proto_bits & 0x02) != 0 {
        protocols.push("USB 2.0".to_string());
    }
    if (proto_bits & 0x04) != 0 {
        protocols.push("USB 3.0+".to_string());
    }
    // Bit 3 (`DeviceIsOperatingAtSuperSpeedPlusOrHigher`)
    let is_ssp = (flag_bits & 0x08) != 0;
    Ok((protocols, is_ssp))
}

fn query_driver_key_name(handle: &SafeHandle, port_number: u32) -> Option<String> {
    let mut buf = vec![0u32; 260];
    // USB_NODE_CONNECTION_DRIVERKEY_NAME starts with `ConnectionIndex: u32`, `ActualLength: u32`, `DriverKeyName: [u16; 1]`.
    buf[0] = port_number;
    let mut returned: u32 = 0;

    // SAFETY: `buf` is 4-byte aligned and sized larger than `USB_NODE_CONNECTION_DRIVERKEY_NAME`.
    let res = unsafe {
        DeviceIoControl(
            handle.raw(),
            IOCTL_USB_GET_NODE_CONNECTION_DRIVERKEY_NAME,
            Some(buf.as_ptr() as *const c_void),
            size_of::<USB_NODE_CONNECTION_DRIVERKEY_NAME>() as u32,
            Some(buf.as_mut_ptr() as *mut c_void),
            (buf.len() * 4) as u32,
            Some(&mut returned),
            None,
        )
    };
    if res.is_err() || returned < 10 {
        return None;
    }
    extract_utf16_after_u32_header(&buf, 2)
}

fn query_configuration_descriptor(
    handle: &SafeHandle,
    port_number: u32,
    config_index: u8,
) -> Result<Vec<u8>> {
    // First fetch the 9-byte Configuration Descriptor header to read exact `wTotalLength`.
    let w_value = (u16::from(USB_CONFIGURATION_DESCRIPTOR_TYPE) << 8) | u16::from(config_index);
    let header = get_descriptor_from_port(handle, port_number, 0x80, 0x06, w_value, 0, 9)?;
    if header.len() < 4 {
        return Err(SystemCoreError::ProtocolError(
            "USB configuration descriptor header shorter than 4 bytes".to_string(),
        ));
    }
    let total_len = u16::from_le_bytes([header[2], header[3]]).clamp(9, 4096);
    get_descriptor_from_port(handle, port_number, 0x80, 0x06, w_value, 0, total_len)
}

fn query_string_lang_id(handle: &SafeHandle, port_number: u32) -> Option<u16> {
    let w_value = u16::from(USB_STRING_DESCRIPTOR_TYPE) << 8;
    let bytes = get_descriptor_from_port(handle, port_number, 0x80, 0x06, w_value, 0, 64).ok()?;
    if bytes.len() >= 4 && bytes[1] == USB_STRING_DESCRIPTOR_TYPE {
        Some(u16::from_le_bytes([bytes[2], bytes[3]]))
    } else {
        None
    }
}

fn query_usb_string(
    handle: &SafeHandle,
    port_number: u32,
    string_index: u8,
    lang_id: u16,
) -> Option<String> {
    let w_value = (u16::from(USB_STRING_DESCRIPTOR_TYPE) << 8) | u16::from(string_index);
    let bytes =
        get_descriptor_from_port(handle, port_number, 0x80, 0x06, w_value, lang_id, 255).ok()?;
    if bytes.len() < 2 || bytes[1] != USB_STRING_DESCRIPTOR_TYPE {
        return None;
    }
    let declared_len = usize::from(bytes[0]).min(bytes.len());
    if declared_len <= 2 {
        return None;
    }
    let payload = &bytes[2..declared_len];
    let wide: Vec<u16> = payload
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

fn get_descriptor_from_port(
    handle: &SafeHandle,
    port_number: u32,
    bm_request: u8,
    b_request: u8,
    w_value: u16,
    w_index: u16,
    w_length: u16,
) -> Result<Vec<u8>> {
    let header_size = offset_of!(USB_DESCRIPTOR_REQUEST, Data);
    let total_size = header_size + usize::from(w_length);
    let mut raw_buf = vec![0u8; total_size];

    let req = USB_DESCRIPTOR_REQUEST {
        ConnectionIndex: port_number,
        SetupPacket: windows::Win32::Devices::Usb::USB_DESCRIPTOR_REQUEST_0 {
            bmRequest: bm_request,
            bRequest: b_request,
            wValue: w_value,
            wIndex: w_index,
            wLength: w_length,
        },
        Data: [0],
    };

    // SAFETY: Writing packed `USB_DESCRIPTOR_REQUEST` header into `raw_buf[..header_size]`.
    unsafe {
        std::ptr::copy_nonoverlapping(
            &req as *const USB_DESCRIPTOR_REQUEST as *const u8,
            raw_buf.as_mut_ptr(),
            header_size,
        );
    }

    let mut returned: u32 = 0;
    // SAFETY: `raw_buf` holds both `USB_DESCRIPTOR_REQUEST` header and `w_length` output bytes.
    let res = unsafe {
        DeviceIoControl(
            handle.raw(),
            IOCTL_USB_GET_DESCRIPTOR_FROM_NODE_CONNECTION,
            Some(raw_buf.as_ptr() as *const c_void),
            raw_buf.len() as u32,
            Some(raw_buf.as_mut_ptr() as *mut c_void),
            raw_buf.len() as u32,
            Some(&mut returned),
            None,
        )
    };

    if res.is_err() {
        // SAFETY: Reading thread-local Win32 error code immediately after IOCTL failure.
        let err = unsafe { GetLastError() };
        return Err(SystemCoreError::PlatformError {
            operation: "IOCTL_USB_GET_DESCRIPTOR_FROM_NODE_CONNECTION".to_string(),
            detail: format!("Win32 error {}", err.0),
        });
    }

    let ret_len = returned as usize;
    if ret_len <= header_size {
        return Ok(Vec::new());
    }
    let payload_end = ret_len.min(raw_buf.len());
    Ok(raw_buf[header_size..payload_end].to_vec())
}

fn enumerate_interface_paths(guid: &GUID) -> Result<Vec<(String, String, Option<String>)>> {
    // SAFETY: Valid GUID pointer and standard SetupAPI flags.
    let raw_set = unsafe {
        SetupDiGetClassDevsW(
            Some(guid),
            PCWSTR::null(),
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    }
    .map_err(|e| SystemCoreError::PlatformError {
        operation: "SetupDiGetClassDevsW(USB)".to_string(),
        detail: e.to_string(),
    })?;
    let info_set = DeviceInfoSet::new(raw_set)?;

    let mut out = Vec::new();
    let mut index = 0u32;

    loop {
        let mut iface_data = SP_DEVICE_INTERFACE_DATA {
            cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            ..Default::default()
        };
        // SAFETY: `info_set` is valid and `iface_data.cbSize` is initialized.
        if unsafe {
            SetupDiEnumDeviceInterfaces(info_set.raw(), None, guid, index, &mut iface_data)
        }
        .is_err()
        {
            // SAFETY: Reading Win32 last error.
            let last = unsafe { GetLastError() };
            if last != ERROR_NO_MORE_ITEMS {
                warn!(
                    index,
                    err = last.0,
                    "SetupDiEnumDeviceInterfaces(USB) failed"
                );
            }
            break;
        }
        index += 1;

        let mut dev_info = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        let Some(path) = get_device_interface_path(&info_set, &iface_data, Some(&mut dev_info))
        else {
            continue;
        };
        let instance_id = get_devprop_string(&info_set, &dev_info, &DEVPKEY_Device_InstanceId)
            .unwrap_or_else(|| path.clone());
        let desc = get_devprop_string(&info_set, &dev_info, &DEVPKEY_Device_FriendlyName)
            .or_else(|| get_devprop_string(&info_set, &dev_info, &DEVPKEY_Device_DeviceDesc));
        out.push((instance_id, path, desc));
    }

    Ok(out)
}

fn extract_utf16_after_u32_header(words: &[u32], skip_u32s: usize) -> Option<String> {
    if words.len() <= skip_u32s {
        return None;
    }
    let mut wide = Vec::with_capacity((words.len() - skip_u32s) * 2);
    for &w in &words[skip_u32s..] {
        let b = w.to_ne_bytes();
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
    let s = String::from_utf16_lossy(&wide).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

fn format_connection_status(code: i32) -> &'static str {
    match code {
        0 => "NoDeviceConnected",
        1 => "DeviceConnected",
        2 => "DeviceFailedEnumeration",
        3 => "DeviceGeneralFailure",
        4 => "DeviceCausedOvercurrent",
        5 => "DeviceNotEnoughPower",
        6 => "DeviceNotEnoughBandwidth",
        7 => "DeviceHubNestedTooDeeply",
        8 => "DeviceInLegacyHub",
        9 => "DeviceEnumerating",
        10 => "DeviceReset",
        _ => "Unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_utf16_string_after_u32_header_safely() {
        // Header u32 + "AB\0\0"
        let words = [0x1234_5678u32, u32::from_le_bytes([b'A', 0, b'B', 0]), 0];
        assert_eq!(
            extract_utf16_after_u32_header(&words, 1).as_deref(),
            Some("AB")
        );
        assert_eq!(extract_utf16_after_u32_header(&[0], 1), None);
    }
}
