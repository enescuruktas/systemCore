use crate::raii::ComGuard;
use system_core::device::parse_vid_pid_from_pnp_id;
use system_core::{
    AudioDeviceInfo, BusType, Capability, CapabilityMap, CapabilityState, DeviceClass,
    DeviceIdentity, DriverInfo, Result, SystemCoreError,
};
use tracing::debug;
use windows::Win32::Devices::Properties::DEVPKEY_Device_ContainerId;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_DISABLED, DEVICE_STATE_NOTPRESENT,
    DEVICE_STATE_UNPLUGGED, DEVICE_STATEMASK_ALL, EDataFlow, ENDPOINT_HARDWARE_SUPPORT_MUTE,
    ENDPOINT_HARDWARE_SUPPORT_VOLUME, IAudioCaptureClient, IAudioClient, IMMDevice,
    IMMDeviceEnumerator, IMMEndpoint, MMDeviceEnumerator, WAVEFORMATEX, eAll, eCapture, eConsole,
    eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, STGM_READ};
use windows::core::{GUID, HSTRING, Interface};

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

/// Snapshot of a specific Windows Core Audio (`IAudioEndpointVolume`) render or capture endpoint.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioEndpointVolumeState {
    pub endpoint_id: String,
    pub data_flow: String,
    pub label: String,
    pub volume_scalar: f32,
    pub muted: bool,
    pub hardware_volume_supported: bool,
    pub hardware_mute_supported: bool,
    pub active: bool,
}

fn open_endpoint_volume(
    endpoint_id: &str,
) -> Result<(IMMDevice, IAudioEndpointVolume, String, String, bool)> {
    let _com = ComGuard::init_multithreaded()?;
    // SAFETY: COM is initialized via `_com`; `MMDeviceEnumerator` is a standard Windows CLSID.
    let enumerator: IMMDeviceEnumerator = unsafe {
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
    }
    .map_err(|e| SystemCoreError::PlatformError {
        operation: "CoCreateInstance(MMDeviceEnumerator)".to_string(),
        detail: e.to_string(),
    })?;

    let h_id = HSTRING::from(endpoint_id);
    // SAFETY: Valid COM call for the exact selected endpoint ID; never falls back to default device.
    let device = unsafe { enumerator.GetDevice(&h_id) }.map_err(|e| {
        SystemCoreError::DeviceNotFound(format!("Selected Windows audio endpoint unavailable: {e}"))
    })?;

    // SAFETY: Valid COM call.
    let state_bits = unsafe { device.GetState() }.unwrap_or(DEVICE_STATE(0));
    let active = state_bits == DEVICE_STATE_ACTIVE;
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

    let mut label = "Audio Endpoint".to_string();
    // SAFETY: Read-only property store access.
    if let Ok(store) = unsafe { device.OpenPropertyStore(STGM_READ) }
        && let Ok(val) = unsafe { store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME) }
    {
        let s = val.to_string();
        if !s.is_empty() {
            label = s;
        }
    }

    // SAFETY: Standard COM activation of `IAudioEndpointVolume` on the selected `IMMDevice`.
    let vol: IAudioEndpointVolume = unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(|e| {
        SystemCoreError::PlatformError {
            operation: "IMMDevice::Activate(IAudioEndpointVolume)".to_string(),
            detail: e.to_string(),
        }
    })?;

    Ok((device, vol, data_flow, label, active))
}

/// Samples a short peak level (`0.0..=1.0`) from the default Windows render loopback endpoint.
pub fn sample_default_render_loopback_peak() -> Result<f32> {
    let mut cap = WasapiLoopbackCapture::open_default_render_loopback()?;
    let levels = cap.sample_levels()?;
    Ok(levels.peak)
}

/// Samples scalar volume, mute state, and hardware support flags from a selected Windows audio endpoint.
pub fn read_audio_endpoint_volume(endpoint_id: &str) -> Result<AudioEndpointVolumeState> {
    let _com = ComGuard::init_multithreaded()?;
    let (_dev, vol, data_flow, label, active) = open_endpoint_volume(endpoint_id)?;

    // SAFETY: `vol` is a valid activated `IAudioEndpointVolume` interface.
    let volume_scalar = unsafe { vol.GetMasterVolumeLevelScalar() }
        .map_err(|e| SystemCoreError::PlatformError {
            operation: "IAudioEndpointVolume::GetMasterVolumeLevelScalar".to_string(),
            detail: e.to_string(),
        })?
        .clamp(0.0, 1.0);
    // SAFETY: `vol` is valid.
    let muted = unsafe { vol.GetMute() }
        .map_err(|e| SystemCoreError::PlatformError {
            operation: "IAudioEndpointVolume::GetMute".to_string(),
            detail: e.to_string(),
        })?
        .as_bool();
    // SAFETY: `vol` is valid.
    let hw_support = unsafe { vol.QueryHardwareSupport() }.unwrap_or(0);

    Ok(AudioEndpointVolumeState {
        endpoint_id: endpoint_id.to_string(),
        data_flow,
        label,
        volume_scalar,
        muted,
        hardware_volume_supported: (hw_support & ENDPOINT_HARDWARE_SUPPORT_VOLUME) != 0,
        hardware_mute_supported: (hw_support & ENDPOINT_HARDWARE_SUPPORT_MUTE) != 0,
        active,
    })
}

/// Sets scalar volume (`0.0..=1.0`) on the exact selected Windows audio endpoint and reads it back.
pub fn set_audio_endpoint_volume(
    endpoint_id: &str,
    scalar: f32,
) -> Result<AudioEndpointVolumeState> {
    let _com = ComGuard::init_multithreaded()?;
    let (_dev, vol, _, _, _) = open_endpoint_volume(endpoint_id)?;
    let clamped = scalar.clamp(0.0, 1.0);
    // SAFETY: `vol` is a valid activated `IAudioEndpointVolume` interface; null event context GUID is documented.
    unsafe { vol.SetMasterVolumeLevelScalar(clamped, std::ptr::null()) }.map_err(|e| {
        SystemCoreError::PlatformError {
            operation: "IAudioEndpointVolume::SetMasterVolumeLevelScalar".to_string(),
            detail: e.to_string(),
        }
    })?;
    read_audio_endpoint_volume(endpoint_id)
}

/// Sets mute state on the exact selected Windows audio endpoint and reads it back.
pub fn set_audio_endpoint_mute(endpoint_id: &str, muted: bool) -> Result<AudioEndpointVolumeState> {
    let _com = ComGuard::init_multithreaded()?;
    let (_dev, vol, _, _, _) = open_endpoint_volume(endpoint_id)?;
    // SAFETY: `vol` is a valid activated `IAudioEndpointVolume` interface; null event context GUID is documented.
    unsafe { vol.SetMute(muted, std::ptr::null()) }.map_err(|e| {
        SystemCoreError::PlatformError {
            operation: "IAudioEndpointVolume::SetMute".to_string(),
            detail: e.to_string(),
        }
    })?;
    read_audio_endpoint_volume(endpoint_id)
}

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

/// Normalized audio amplitude and 8-band spectral snapshot (`0.0..=1.0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioLevels {
    pub peak: f32,
    pub rms: f32,
    pub bands: [f32; 8],
}

impl Default for AudioLevels {
    fn default() -> Self {
        Self {
            peak: 0.0,
            rms: 0.0,
            bands: [0.0; 8],
        }
    }
}

const BAND_FREQUENCIES_HZ: [f32; 8] = [60.0, 150.0, 320.0, 650.0, 1300.0, 2600.0, 5200.0, 10_000.0];

/// Little-endian bytes of `KSDATAFORMAT_SUBTYPE_IEEE_FLOAT` (`00000003-0000-0010-8000-00AA00389B71`).
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT_BYTES: [u8; 16] = [
    0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

struct CoTaskWaveFormatGuard(*mut WAVEFORMATEX);

impl Drop for CoTaskWaveFormatGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was allocated by `IAudioClient::GetMixFormat` via COM task allocator.
            unsafe { CoTaskMemFree(Some(self.0 as *const _)) };
            self.0 = std::ptr::null_mut();
        }
    }
}

/// RAII WASAPI shared-mode render loopback audio capture session.
pub struct WasapiLoopbackCapture {
    _com: ComGuard,
    client: IAudioClient,
    capture: IAudioCaptureClient,
    channels: u16,
    bits_per_sample: u16,
    is_float: bool,
    sample_rate: u32,
}

impl WasapiLoopbackCapture {
    /// Opens the default console render endpoint in shared WASAPI loopback mode and starts capture.
    pub fn open_default_render_loopback() -> Result<Self> {
        let com = ComGuard::init_multithreaded()?;

        // SAFETY: `com` initialized MTA COM on this thread; `MMDeviceEnumerator` is a standard CLSID.
        let enumerator: IMMDeviceEnumerator = unsafe {
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        }
        .map_err(|e| SystemCoreError::PlatformError {
            operation: "CoCreateInstance(MMDeviceEnumerator)".to_string(),
            detail: e.to_string(),
        })?;

        // SAFETY: Valid COM call retrieving the active default console audio render device.
        let device =
            unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }.map_err(|e| {
                SystemCoreError::PlatformError {
                    operation: "IMMDeviceEnumerator::GetDefaultAudioEndpoint".to_string(),
                    detail: e.to_string(),
                }
            })?;

        // SAFETY: Activating `IAudioClient` on valid `IMMDevice` interface.
        let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(|e| {
            SystemCoreError::PlatformError {
                operation: "IMMDevice::Activate(IAudioClient)".to_string(),
                detail: e.to_string(),
            }
        })?;

        // SAFETY: `GetMixFormat` allocates a `WAVEFORMATEX` via COM task memory, guarded below.
        let mix_ptr =
            unsafe { client.GetMixFormat() }.map_err(|e| SystemCoreError::PlatformError {
                operation: "IAudioClient::GetMixFormat".to_string(),
                detail: e.to_string(),
            })?;
        let _mix_guard = CoTaskWaveFormatGuard(mix_ptr);
        if mix_ptr.is_null() {
            return Err(SystemCoreError::PlatformError {
                operation: "IAudioClient::GetMixFormat".to_string(),
                detail: "Returned null WAVEFORMATEX pointer".to_string(),
            });
        }

        // SAFETY: `mix_ptr` is non-null and initialized by WASAPI `GetMixFormat`.
        let wf = unsafe { *mix_ptr };
        let channels = wf.nChannels;
        let sample_rate = wf.nSamplesPerSec;
        let format_tag = wf.wFormatTag;
        let bits_per_sample = wf.wBitsPerSample;
        let cb_size = wf.cbSize;
        if channels == 0 || sample_rate == 0 {
            return Err(SystemCoreError::PlatformError {
                operation: "IAudioClient::GetMixFormat".to_string(),
                detail: "Invalid audio format channels or sample rate (0)".to_string(),
            });
        }

        let is_float = if format_tag == 3 {
            true
        } else if format_tag == 0xFFFE && cb_size >= 22 {
            // SAFETY: When `wFormatTag == WAVE_FORMAT_EXTENSIBLE` (0xFFFE) and `cbSize >= 22`,
            // `WAVEFORMATEXTENSIBLE` layout places the 16-byte `SubFormat` GUID at
            // `size_of::<WAVEFORMATEX>() + 6` bytes from `mix_ptr`.
            let subformat_ptr =
                unsafe { (mix_ptr as *const u8).add(std::mem::size_of::<WAVEFORMATEX>() + 6) };
            // SAFETY: Bounds guaranteed by `cbSize >= 22` in `WAVEFORMATEXTENSIBLE`.
            let subformat = unsafe { std::slice::from_raw_parts(subformat_ptr, 16) };
            subformat == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT_BYTES
        } else {
            false
        };

        if !((is_float && bits_per_sample == 32) || (!is_float && bits_per_sample == 16)) {
            return Err(SystemCoreError::PlatformError {
                operation: "WasapiLoopbackCapture".to_string(),
                detail: format!(
                    "Unsupported mix format (tag=0x{format_tag:04X}, bits={bits_per_sample}, float={is_float})"
                ),
            });
        }

        // SAFETY: `mix_ptr` points to a valid `WAVEFORMATEX` for `Initialize`.
        unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                500_000, // 50 ms buffer (in 100 ns units)
                0,
                mix_ptr,
                None,
            )
        }
        .map_err(|e| SystemCoreError::PlatformError {
            operation: "IAudioClient::Initialize(LOOPBACK)".to_string(),
            detail: e.to_string(),
        })?;

        // SAFETY: Valid COM call retrieving `IAudioCaptureClient` after successful `Initialize`.
        let capture: IAudioCaptureClient =
            unsafe { client.GetService() }.map_err(|e| SystemCoreError::PlatformError {
                operation: "IAudioClient::GetService(IAudioCaptureClient)".to_string(),
                detail: e.to_string(),
            })?;

        // SAFETY: Starts the initialized WASAPI loopback stream.
        unsafe { client.Start() }.map_err(|e| SystemCoreError::PlatformError {
            operation: "IAudioClient::Start".to_string(),
            detail: e.to_string(),
        })?;

        Ok(Self {
            _com: com,
            client,
            capture,
            channels,
            bits_per_sample,
            is_float,
            sample_rate,
        })
    }

    /// Drains pending WASAPI loopback packets and returns normalized peak, RMS, and 8-band levels.
    pub fn sample_levels(&mut self) -> Result<AudioLevels> {
        const MAX_MONO_SAMPLES: usize = 8192;
        let mut mono = Vec::with_capacity(2048);
        let ch = usize::from(self.channels);
        let bytes_per_frame = ch.saturating_mul(usize::from(self.bits_per_sample / 8));
        if ch == 0 || bytes_per_frame == 0 {
            return Ok(AudioLevels::default());
        }

        for _ in 0..32 {
            // SAFETY: Valid COM call querying next packet frame count.
            let packet_frames = unsafe { self.capture.GetNextPacketSize() }.map_err(|e| {
                SystemCoreError::PlatformError {
                    operation: "IAudioCaptureClient::GetNextPacketSize".to_string(),
                    detail: e.to_string(),
                }
            })?;
            if packet_frames == 0 {
                break;
            }

            let mut data_ptr: *mut u8 = std::ptr::null_mut();
            let mut num_frames: u32 = 0;
            let mut flags: u32 = 0;

            // SAFETY: Output pointers are valid stack locals; WASAPI supplies buffer until `ReleaseBuffer`.
            unsafe {
                self.capture
                    .GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None)
            }
            .map_err(|e| SystemCoreError::PlatformError {
                operation: "IAudioCaptureClient::GetBuffer".to_string(),
                detail: e.to_string(),
            })?;

            let is_silent = (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0;
            if !is_silent && !data_ptr.is_null() && num_frames > 0 && mono.len() < MAX_MONO_SAMPLES
            {
                let total_bytes = (num_frames as usize).saturating_mul(bytes_per_frame);
                // SAFETY: `GetBuffer` returned `num_frames` frames of `bytes_per_frame` bytes at `data_ptr`.
                let raw = unsafe { std::slice::from_raw_parts(data_ptr, total_bytes) };
                downmix_packet_to_mono(raw, ch, self.is_float, &mut mono, MAX_MONO_SAMPLES);
            }

            // SAFETY: Matches the successful `GetBuffer` call above with exact `num_frames`.
            unsafe { self.capture.ReleaseBuffer(num_frames) }.map_err(|e| {
                SystemCoreError::PlatformError {
                    operation: "IAudioCaptureClient::ReleaseBuffer".to_string(),
                    detail: e.to_string(),
                }
            })?;
        }

        Ok(analyze_mono_pcm(&mono, self.sample_rate))
    }
}

impl Drop for WasapiLoopbackCapture {
    fn drop(&mut self) {
        // SAFETY: Stops an active `IAudioClient` stream cleanly during RAII teardown.
        let _ = unsafe { self.client.Stop() };
    }
}

fn downmix_packet_to_mono(
    raw: &[u8],
    channels: usize,
    is_float: bool,
    out: &mut Vec<f32>,
    max_samples: usize,
) {
    let inv_ch = 1.0 / (channels as f32);
    if is_float {
        let frame_bytes = channels * 4;
        for frame in raw.chunks_exact(frame_bytes) {
            if out.len() >= max_samples {
                break;
            }
            let mut sum = 0.0f32;
            for sample_bytes in frame.as_chunks::<4>().0 {
                let s = f32::from_le_bytes(*sample_bytes);
                if s.is_finite() {
                    sum += s;
                }
            }
            out.push((sum * inv_ch).clamp(-1.0, 1.0));
        }
    } else {
        let frame_bytes = channels * 2;
        for frame in raw.chunks_exact(frame_bytes) {
            if out.len() >= max_samples {
                break;
            }
            let mut sum = 0.0f32;
            for sample_bytes in frame.as_chunks::<2>().0 {
                sum += f32::from(i16::from_le_bytes(*sample_bytes)) / 32768.0;
            }
            out.push((sum * inv_ch).clamp(-1.0, 1.0));
        }
    }
}

/// Computes normalized `peak`, `rms`, and 8-band Goertzel energies from mono PCM samples (`-1.0..=1.0`).
pub fn analyze_mono_pcm(samples: &[f32], sample_rate: u32) -> AudioLevels {
    if samples.is_empty() || sample_rate == 0 {
        return AudioLevels::default();
    }

    let mut peak = 0.0f32;
    let mut sum_sq = 0.0f32;
    for &s in samples {
        let abs = s.abs();
        if abs > peak {
            peak = abs;
        }
        sum_sq += s * s;
    }
    let rms = (sum_sq / (samples.len() as f32)).sqrt().clamp(0.0, 1.0);
    peak = peak.clamp(0.0, 1.0);

    let n = samples.len() as f32;
    let sr = sample_rate as f32;
    let mut bands = [0.0f32; 8];
    for (idx, &freq) in BAND_FREQUENCIES_HZ.iter().enumerate() {
        if freq >= sr * 0.49 {
            bands[idx] = rms;
            continue;
        }
        let omega = 2.0 * std::f32::consts::PI * (freq / sr);
        let coeff = 2.0 * omega.cos();
        let mut s_prev = 0.0f32;
        let mut s_prev2 = 0.0f32;
        for &x in samples {
            let s = x + coeff * s_prev - s_prev2;
            s_prev2 = s_prev;
            s_prev = s;
        }
        let power = (s_prev2 * s_prev2 + s_prev * s_prev - coeff * s_prev * s_prev2).max(0.0);
        let mag = (2.0 * power.sqrt() / n) * 2.5;
        bands[idx] = mag.clamp(0.0, 1.0);
    }

    AudioLevels { peak, rms, bands }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyzes_silence_and_sine_wave_mono_pcm_levels() {
        let silent = analyze_mono_pcm(&[0.0; 512], 48_000);
        assert_eq!(silent, AudioLevels::default());

        let sr = 48_000u32;
        let sine_150: Vec<f32> = (0..1024)
            .map(|i| {
                let t = (i as f32) / (sr as f32);
                0.8 * (2.0 * std::f32::consts::PI * 150.0 * t).sin()
            })
            .collect();
        let levels = analyze_mono_pcm(&sine_150, sr);
        assert!(levels.peak > 0.75);
        assert!(levels.rms > 0.50);
        assert!(levels.bands[1] > levels.bands[6]);
    }
}
