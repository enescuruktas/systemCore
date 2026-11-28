use crate::raii::ComGuard;
use system_core::device::parse_vid_pid_from_pnp_id;
use system_core::{
    AudioDeviceInfo, BusType, Capability, CapabilityMap, CapabilityState, DeviceClass,
    DeviceIdentity, DriverInfo, Result, SystemCoreError,
};
use tracing::debug;
use windows::Win32::Devices::Properties::DEVPKEY_Device_ContainerId;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_DISABLED, DEVICE_STATE_NOTPRESENT,
    DEVICE_STATE_UNPLUGGED, DEVICE_STATEMASK_ALL, EDataFlow, IMMDevice, IMMDeviceEnumerator,
    IMMEndpoint, MMDeviceEnumerator, eAll, eCapture, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows::core::{GUID, Interface};

/// `PKEY_Device_FriendlyName`: `{A45C254E-DF1C-4EFD-8020-67D146A850E0}`, pid 14.
const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

/// `PKEY_DeviceInterface_FriendlyName`: `{026E516E-B814-414B-83CD-856D6FEF4822}`, pid 2.
const PKEY_DEVICE_INTERFACE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x026e516e_b814_414b_83cd_856d6fef4822),
    pid: 2,
};

/// `PKEY_Device_InstanceId`: `{78C34FC8-104A-4ACA-9EA4-524D52996E57}`, pid 256.
const PKEY_DEVICE_INSTANCE_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x78c34fc8_104a_4aca_9ea4_524d52996e57),
    pid: 256,
};

/// Enumerates Windows Core Audio (WASAPI) render and capture endpoints.
pub fn enumerate_audio_endpoints() -> Result<Vec<DeviceIdentity>> {
    let _com = ComGuard::init_multithreaded()?;

    // SAFETY: COM is initialized via `_com`; `MMDeviceEnumerator` is a standard Windows CLSID.
    let enumerator: IMMDeviceEnumerator = unsafe {
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
    }
    .map_err(|e| SystemCoreError::PlatformError {
        operation: "CoCreateInstance(MMDeviceEnumerator)".to_string(),
        detail: e.to_string(),
    })?;

    // SAFETY: Valid COM interface call.
    let collection =
        unsafe { enumerator.EnumAudioEndpoints(eAll, DEVICE_STATE(DEVICE_STATEMASK_ALL)) }
            .map_err(|e| SystemCoreError::PlatformError {
                operation: "IMMDeviceEnumerator::EnumAudioEndpoints".to_string(),
                detail: e.to_string(),
            })?;

    // SAFETY: Valid COM interface call.
    let count = unsafe { collection.GetCount() }.map_err(|e| SystemCoreError::PlatformError {
        operation: "IMMDeviceCollection::GetCount".to_string(),
        detail: e.to_string(),
    })?;

    let mut devices = Vec::with_capacity(count as usize);

    for idx in 0..count {
        // SAFETY: `idx < count`.
        let device = match unsafe { collection.Item(idx) } {
            Ok(d) => d,
            Err(err) => {
                debug!(idx, error = %err, "Failed to retrieve audio endpoint item");
                continue;
            }
        };

        if let Some(identity) = inspect_audio_device(&device) {
            devices.push(identity);
        }
    }

    Ok(devices)
}

fn inspect_audio_device(device: &IMMDevice) -> Option<DeviceIdentity> {
    // SAFETY: Valid COM call returning CoTaskMem-allocated PWSTR.
    let raw_id = unsafe { device.GetId() }.ok()?;
    // SAFETY: `raw_id` is a valid null-terminated UTF-16 string returned by `GetId()`.
    let endpoint_id = unsafe { raw_id.to_string() }.unwrap_or_default();
    // SAFETY: `raw_id` must be freed via `CoTaskMemFree`.
    unsafe { CoTaskMemFree(Some(raw_id.0 as *const _)) };

    // SAFETY: Valid COM call.
    let state_bits = unsafe { device.GetState() }.unwrap_or(DEVICE_STATE(0));
    let state_str = format_audio_state(state_bits);

    let data_flow = device
        .cast::<IMMEndpoint>()
        .ok()
        .and_then(|ep| {
            // SAFETY: Valid COM call on cast `IMMEndpoint`.
            unsafe { ep.GetDataFlow() }.ok()
        })
        .map(format_data_flow)
        .unwrap_or("Unknown")
        .to_string();

    let mut friendly_name = None;
    let mut interface_friendly_name = None;
    let mut pnp_instance_id = None;
    let mut container_id = None;

    // SAFETY: Read-only property store access.
    if let Ok(store) = unsafe { device.OpenPropertyStore(STGM_READ) } {
        if let Ok(val) = unsafe { store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME) } {
            let s = val.to_string();
            if !s.is_empty() {
                friendly_name = Some(s);
            }
        }
        if let Ok(val) = unsafe { store.GetValue(&PKEY_DEVICE_INTERFACE_FRIENDLY_NAME) } {
            let s = val.to_string();
            if !s.is_empty() {
                interface_friendly_name = Some(s);
            }
        }
        if let Ok(val) = unsafe { store.GetValue(&PKEY_DEVICE_INSTANCE_ID) } {
            let s = val.to_string();
            if !s.is_empty() {
                pnp_instance_id = Some(s);
            }
        }
        let pkey_container = PROPERTYKEY {
            fmtid: DEVPKEY_Device_ContainerId.fmtid,
            pid: DEVPKEY_Device_ContainerId.pid,
        };
        if let Ok(val) = unsafe { store.GetValue(&pkey_container) } {
            let s = val.to_string();
            if !s.is_empty() {
                container_id = Some(s);
            }
        }
    }

    let instance_id = pnp_instance_id
        .clone()
        .unwrap_or_else(|| endpoint_id.clone());
    let (vid, pid) = parse_vid_pid_from_pnp_id(&instance_id);

    let mut capabilities = CapabilityMap::new();
    capabilities.set(
        Capability::AudioEndpointInfo,
        CapabilityState::supported_with(format!("{data_flow}, {state_str}")),
    );

    Some(DeviceIdentity {
        bus_type: BusType::Audio,
        device_class: DeviceClass::AudioEndpoint,
        vid,
        pid,
        manufacturer: None,
        product: friendly_name.clone(),
        friendly_name,
        serial_number: None,
        instance_id,
        device_path: Some(endpoint_id.clone()),
        parent_instance_id: None,
        container_id,
        hardware_ids: Vec::new(),
        driver: DriverInfo::default(),
        hid: None,
        audio: Some(AudioDeviceInfo {
            endpoint_id,
            data_flow,
            state: state_str.to_string(),
            interface_friendly_name,
        }),
        bluetooth: None,
        matched_profile: None,
        capabilities,
    })
}

fn format_data_flow(flow: EDataFlow) -> &'static str {
    if flow == eRender {
        "Render"
    } else if flow == eCapture {
        "Capture"
    } else {
        "All/Unknown"
    }
}

fn format_audio_state(state: DEVICE_STATE) -> &'static str {
    if state == DEVICE_STATE_ACTIVE {
        "Active"
    } else if state == DEVICE_STATE_DISABLED {
        "Disabled"
    } else if state == DEVICE_STATE_NOTPRESENT {
        "NotPresent"
    } else if state == DEVICE_STATE_UNPLUGGED {
        "Unplugged"
    } else {
        "Unknown"
    }
}
