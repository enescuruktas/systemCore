//! Native Windows WinRT Bluetooth Classic & BLE discovery, radio status,
//! and strictly allowlisted standard GATT/Classic inspection.
//!
//! Passive discovery NEVER sends vendor GATT reads, CCCD notification writes,
//! or manufacturer-specific traffic.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};
use system_core::{
    BLE_BATTERY_LEVEL_CHAR_UUID, BLE_BATTERY_SERVICE_UUID, BLE_DEVICE_INFO_SERVICE_UUID,
    BLE_HID_SERVICE_UUID, BluetoothInspectionSnapshot, BluetoothRadioState,
    GattCharacteristicProperties, GattCharacteristicSummary, GattCommunicationOutcome,
    GattServiceSummary, PairingState, PhysicalTransport, Result, StandardDeviceInformation,
    SystemCoreError, TelemetryValue, normalize_bluetooth_uuid, parse_ble_pnp_id,
    validate_standard_battery_read,
};
use tracing::debug;
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCharacteristic, GattCharacteristicProperties as WinRtGattProps, GattCommunicationStatus,
};
use windows::Devices::Bluetooth::{
    BluetoothCacheMode, BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice,
};
use windows::Devices::Enumeration::{
    DeviceInformation, DeviceInformationKind, DeviceInformationUpdate, DeviceWatcher,
};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::{GUID, HSTRING, IInspectable, Interface, Ref};
use windows_collections::IIterable;

/// Windows Settings URI for Bluetooth pairing and radio management.
pub const WINDOWS_BLUETOOTH_SETTINGS_URI: &str = "ms-settings:bluetooth";

/// RAII guard ensuring the WinRT apartment is initialized on the calling thread
/// and uninitialized cleanly on every return/error path.
pub struct WinRtGuard {
    should_uninitialize: bool,
}

impl WinRtGuard {
    pub fn initialize_mta() -> Result<Self> {
        // SAFETY: RoInitialize initializes the Windows Runtime apartment for the current
        // thread; return values S_OK/S_FALSE indicate ownership, while RPC_E_CHANGED_MODE
        // indicates an already-initialized apartment that we must not uninitialize.
        let hr = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        match hr {
            Ok(()) => Ok(Self {
                should_uninitialize: true,
            }),
            Err(err) if err.code() == S_OK || err.code() == S_FALSE => Ok(Self {
                should_uninitialize: true,
            }),
            Err(err) if err.code() == RPC_E_CHANGED_MODE => Ok(Self {
                should_uninitialize: false,
            }),
            Err(err) => Err(SystemCoreError::PlatformError {
                operation: "RoInitialize".to_string(),
                detail: err.to_string(),
            }),
        }
    }
}

impl Drop for WinRtGuard {
    fn drop(&mut self) {
        if self.should_uninitialize {
            // SAFETY: Paired with successful RoInitialize(S_OK/S_FALSE) on the same thread.
            unsafe {
                RoUninitialize();
            }
        }
    }
}

/// Discovered Bluetooth Classic or BLE device record returned by WinRT enumeration.
#[derive(Debug, Clone)]
pub struct WinRtBluetoothDeviceRecord {
    pub winrt_id: String,
    pub name: String,
    pub transport: PhysicalTransport,
    pub paired: PairingState,
    pub can_pair: bool,
    pub connected: Option<bool>,
    pub container_id: Option<String>,
    pub address_hint: Option<String>,
    pub is_keyboard_candidate: bool,
    pub keyboard_evidence: Vec<String>,
}

/// Real-time watch event emitted by `WinRtBluetoothWatcher`.
#[derive(Debug, Clone)]
pub enum BluetoothWatchEvent {
    Added(WinRtBluetoothDeviceRecord),
    Updated {
        winrt_id: String,
        transport: PhysicalTransport,
    },
    Removed {
        winrt_id: String,
        transport: PhysicalTransport,
    },
    EnumerationCompleted(PhysicalTransport),
}

/// RAII wrapper around separate Classic and BLE `DeviceWatcher` instances.
pub struct WinRtBluetoothWatcher {
    classic: DeviceWatcher,
    le: DeviceWatcher,
    rx: Receiver<BluetoothWatchEvent>,
}

impl WinRtBluetoothWatcher {
    /// Starts passive Classic and BLE watchers (paired + discoverable).
    pub fn start(include_unpaired: bool) -> Result<Self> {
        let _guard = WinRtGuard::initialize_mta()?;
        let (tx, rx) = mpsc::channel();

        let classic_filter = if include_unpaired {
            HSTRING::from(
                r#"System.Devices.Aep.ProtocolId:="{e0cbf06c-cd8b-4647-bb8a-263b43f0f974}""#,
            )
        } else {
            BluetoothDevice::GetDeviceSelectorFromPairingState(true).map_err(|e| {
                SystemCoreError::PlatformError {
                    operation: "BluetoothDevice::GetDeviceSelectorFromPairingState".to_string(),
                    detail: e.to_string(),
                }
            })?
        };

        let le_filter = if include_unpaired {
            HSTRING::from(
                r#"System.Devices.Aep.ProtocolId:="{bb7bb05e-5972-42b5-94fc-76eaa7084d49}""#,
            )
        } else {
            BluetoothLEDevice::GetDeviceSelectorFromPairingState(true).map_err(|e| {
                SystemCoreError::PlatformError {
                    operation: "BluetoothLEDevice::GetDeviceSelectorFromPairingState".to_string(),
                    detail: e.to_string(),
                }
            })?
        };

        let classic = DeviceInformation::CreateWatcherAqsFilter(&classic_filter).map_err(|e| {
            SystemCoreError::PlatformError {
                operation: "CreateWatcherAqsFilter(Classic)".to_string(),
                detail: e.to_string(),
            }
        })?;
        let le = DeviceInformation::CreateWatcherAqsFilter(&le_filter).map_err(|e| {
            SystemCoreError::PlatformError {
                operation: "CreateWatcherAqsFilter(BLE)".to_string(),
                detail: e.to_string(),
            }
        })?;

        wire_watcher_handlers(&classic, PhysicalTransport::BluetoothClassic, &tx)?;
        wire_watcher_handlers(&le, PhysicalTransport::BluetoothLe, &tx)?;

        classic
            .Start()
            .map_err(|e| SystemCoreError::PlatformError {
                operation: "DeviceWatcher::Start(Classic)".to_string(),
                detail: e.to_string(),
            })?;
        le.Start().map_err(|e| SystemCoreError::PlatformError {
            operation: "DeviceWatcher::Start(BLE)".to_string(),
            detail: e.to_string(),
        })?;

        Ok(Self { classic, le, rx })
    }

    /// Drains currently queued watcher events without blocking.
    pub fn drain_events(&self) -> Vec<BluetoothWatchEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            out.push(ev);
        }
        out
    }
}

impl Drop for WinRtBluetoothWatcher {
    fn drop(&mut self) {
        let _ = self.classic.Stop();
        let _ = self.le.Stop();
    }
}

fn wire_watcher_handlers(
    watcher: &DeviceWatcher,
    transport: PhysicalTransport,
    tx: &mpsc::Sender<BluetoothWatchEvent>,
) -> Result<()> {
    let tx_add = tx.clone();
    watcher
        .Added(&TypedEventHandler::new(
            move |_sender: Ref<DeviceWatcher>, info: Ref<DeviceInformation>| {
                if let Some(dev) = info.as_ref()
                    && let Ok(record) = device_info_to_record(dev, transport)
                {
                    let _ = tx_add.send(BluetoothWatchEvent::Added(record));
                }
                Ok(())
            },
        ))
        .map_err(|e| SystemCoreError::PlatformError {
            operation: "DeviceWatcher::Added".to_string(),
            detail: e.to_string(),
        })?;

    let tx_upd = tx.clone();
    watcher
        .Updated(&TypedEventHandler::new(
            move |_sender: Ref<DeviceWatcher>, upd: Ref<DeviceInformationUpdate>| {
                if let Some(u) = upd.as_ref()
                    && let Ok(id) = u.Id()
                {
                    let _ = tx_upd.send(BluetoothWatchEvent::Updated {
                        winrt_id: id.to_string_lossy(),
                        transport,
                    });
                }
                Ok(())
            },
        ))
        .map_err(|e| SystemCoreError::PlatformError {
            operation: "DeviceWatcher::Updated".to_string(),
            detail: e.to_string(),
        })?;

    let tx_rem = tx.clone();
    watcher
        .Removed(&TypedEventHandler::new(
            move |_sender: Ref<DeviceWatcher>, upd: Ref<DeviceInformationUpdate>| {
                if let Some(u) = upd.as_ref()
                    && let Ok(id) = u.Id()
                {
                    let _ = tx_rem.send(BluetoothWatchEvent::Removed {
                        winrt_id: id.to_string_lossy(),
                        transport,
                    });
                }
                Ok(())
            },
        ))
        .map_err(|e| SystemCoreError::PlatformError {
            operation: "DeviceWatcher::Removed".to_string(),
            detail: e.to_string(),
        })?;

    let tx_done = tx.clone();
    watcher
        .EnumerationCompleted(&TypedEventHandler::new(
            move |_sender: Ref<DeviceWatcher>, _args: Ref<IInspectable>| {
                let _ = tx_done.send(BluetoothWatchEvent::EnumerationCompleted(transport));
                Ok(())
            },
        ))
        .map_err(|e| SystemCoreError::PlatformError {
            operation: "DeviceWatcher::EnumerationCompleted".to_string(),
            detail: e.to_string(),
        })?;

    Ok(())
}

/// Runs a WinRT job on a dedicated MTA-initialized worker thread with bounded waiting
/// and cooperative cancellation. Never blocks indefinitely on a hung OS call.
fn run_winrt_bounded<T, F>(
    operation_name: &str,
    timeout: Duration,
    cancel: &AtomicBool,
    job: F,
) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T> + Send + 'static,
{
    if cancel.load(Ordering::Relaxed) {
        return Err(SystemCoreError::Cancelled(format!(
            "{operation_name} cancelled before start"
        )));
    }

    let (tx, rx) = mpsc::channel();
    let op_label = operation_name.to_string();
    thread::spawn(move || {
        let res = match WinRtGuard::initialize_mta() {
            Ok(_guard) => job(),
            Err(err) => Err(err),
        };
        let _ = tx.send(res);
    });

    let deadline = Instant::now() + timeout;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(SystemCoreError::Cancelled(format!(
                "{op_label} cancelled while waiting"
            )));
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(SystemCoreError::Timeout {
                timeout_ms: timeout.as_millis() as u64,
                context: op_label,
            });
        }
        let step = (deadline - now).min(Duration::from_millis(50));
        match rx.recv_timeout(step) {
            Ok(res) => return res,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                return Err(SystemCoreError::PlatformError {
                    operation: op_label,
                    detail: "WinRT worker thread exited without returning a result".to_string(),
                });
            }
        }
    }
}

fn try_cancel_async<T>(_op: &T) {
    // Cooperative cancellation is enforced by `run_winrt_bounded` without blocking on OS cancellation.
}

/// Queries the Windows Bluetooth radio state using `Windows.Devices.Radios.Radio`.
pub fn query_bluetooth_radio_state(timeout: Duration, cancel: &AtomicBool) -> BluetoothRadioState {
    let result = run_winrt_bounded("Radio::GetRadiosAsync", timeout, cancel, || {
        let op = Radio::GetRadiosAsync().map_err(|e| SystemCoreError::PlatformError {
            operation: "Radio::GetRadiosAsync".to_string(),
            detail: e.to_string(),
        })?;
        let radios = op.join().map_err(|e| {
            try_cancel_async(&op);
            let msg = e.to_string();
            if msg.contains("0x80070005") || msg.to_ascii_lowercase().contains("access") {
                SystemCoreError::AccessDenied(msg)
            } else {
                SystemCoreError::PlatformError {
                    operation: "Radio::GetRadiosAsync::join".to_string(),
                    detail: msg,
                }
            }
        })?;

        let mut saw_bt = false;
        let mut state = BluetoothRadioState::Missing;
        let count = radios.Size().unwrap_or(0);
        for idx in 0..count {
            if let Ok(radio) = radios.GetAt(idx)
                && radio.Kind().ok() == Some(RadioKind::Bluetooth)
            {
                saw_bt = true;
                state = match radio.State().ok() {
                    Some(RadioState::On) => BluetoothRadioState::On,
                    Some(RadioState::Off) => BluetoothRadioState::Off,
                    Some(RadioState::Disabled) => BluetoothRadioState::Disabled,
                    _ => BluetoothRadioState::Unknown,
                };
                if state == BluetoothRadioState::On {
                    break;
                }
            }
        }
        if !saw_bt {
            Ok(BluetoothRadioState::Missing)
        } else {
            Ok(state)
        }
    });

    match result {
        Ok(state) => state,
        Err(SystemCoreError::AccessDenied(_)) => BluetoothRadioState::AccessDenied,
        Err(err) => {
            debug!(error = %err, "Bluetooth radio query failed");
            BluetoothRadioState::Unknown
        }
    }
}

/// Passively enumerates Bluetooth Classic and Bluetooth LE devices via WinRT `DeviceInformation`
/// without initiating connections, GATT reads, or CCCD subscriptions.
///
/// Paired devices are always enumerated first in their own bounded call so a slow or timed-out
/// unpaired inquiry scan never discards already-paired keyboards.
pub fn enumerate_winrt_bluetooth_devices(
    include_unpaired: bool,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<Vec<WinRtBluetoothDeviceRecord>> {
    let mut records = run_winrt_bounded(
        "enumerate_winrt_bluetooth_devices(paired)",
        timeout,
        cancel,
        || {
            let mut paired = Vec::new();
            let mut last_err: Option<SystemCoreError> = None;

            match BluetoothDevice::GetDeviceSelectorFromPairingState(true) {
                Ok(classic_paired) => {
                    if let Err(err) = collect_selector_devices(
                        &classic_paired,
                        PhysicalTransport::BluetoothClassic,
                        &mut paired,
                    ) {
                        debug!(error = %err, "Classic paired WinRT enumeration failed");
                        last_err = Some(err);
                    }
                }
                Err(e) => {
                    last_err = Some(SystemCoreError::PlatformError {
                        operation: "BluetoothDevice::GetDeviceSelectorFromPairingState".to_string(),
                        detail: e.to_string(),
                    });
                }
            }

            match BluetoothLEDevice::GetDeviceSelectorFromPairingState(true) {
                Ok(le_paired) => {
                    if let Err(err) = collect_selector_devices(
                        &le_paired,
                        PhysicalTransport::BluetoothLe,
                        &mut paired,
                    ) {
                        debug!(error = %err, "BLE paired WinRT enumeration failed");
                        last_err = Some(err);
                    }
                }
                Err(e) => {
                    last_err = Some(SystemCoreError::PlatformError {
                        operation: "BluetoothLEDevice::GetDeviceSelectorFromPairingState"
                            .to_string(),
                        detail: e.to_string(),
                    });
                }
            }

            if paired.is_empty()
                && let Some(err) = last_err
            {
                return Err(err);
            }

            Ok(paired)
        },
    )?;

    if include_unpaired && !cancel.load(Ordering::Relaxed) {
        let unpaired_timeout = timeout.min(Duration::from_secs(3));
        match run_winrt_bounded(
            "enumerate_winrt_bluetooth_devices(unpaired)",
            unpaired_timeout,
            cancel,
            || {
                let mut unpaired = Vec::new();
                if let Ok(le_unpaired) = BluetoothLEDevice::GetDeviceSelectorFromPairingState(false)
                {
                    let _ = collect_selector_devices(
                        &le_unpaired,
                        PhysicalTransport::BluetoothLe,
                        &mut unpaired,
                    );
                }
                if let Ok(classic_unpaired) =
                    BluetoothDevice::GetDeviceSelectorFromPairingState(false)
                {
                    let _ = collect_selector_devices(
                        &classic_unpaired,
                        PhysicalTransport::BluetoothClassic,
                        &mut unpaired,
                    );
                }
                Ok(unpaired)
            },
        ) {
            Ok(extra) => {
                for rec in extra {
                    if !records.iter().any(|existing| {
                        existing.winrt_id == rec.winrt_id && existing.transport == rec.transport
                    }) {
                        records.push(rec);
                    }
                }
            }
            Err(err) => {
                debug!(
                    error = %err,
                    paired_count = records.len(),
                    "Optional unpaired WinRT Bluetooth scan did not complete; preserving paired devices"
                );
            }
        }
    }

    Ok(records)
}

fn collect_selector_devices(
    selector: &HSTRING,
    transport: PhysicalTransport,
    out: &mut Vec<WinRtBluetoothDeviceRecord>,
) -> Result<()> {
    let additional = IIterable::<HSTRING>::from(vec![
        HSTRING::from("System.Devices.Aep.IsConnected"),
        HSTRING::from("System.Devices.Aep.ContainerId"),
        HSTRING::from("System.Devices.Aep.DeviceAddress"),
        HSTRING::from("System.Devices.Aep.IsPaired"),
        HSTRING::from("System.Devices.Aep.Category"),
    ]);
    let op = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
        selector,
        &additional,
        DeviceInformationKind::AssociationEndpoint,
    )
    .or_else(|_| {
        DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(selector, &additional)
    })
    .or_else(|_| DeviceInformation::FindAllAsyncAqsFilter(selector))
    .map_err(|e| SystemCoreError::PlatformError {
        operation: "DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties"
            .to_string(),
        detail: e.to_string(),
    })?;
    let collection = op.join().map_err(|e| {
        try_cancel_async(&op);
        SystemCoreError::PlatformError {
            operation: "DeviceInformation::FindAllAsyncAqsFilter::join".to_string(),
            detail: e.to_string(),
        }
    })?;

    let count = collection.Size().unwrap_or(0);
    for idx in 0..count {
        if let Ok(info) = collection.GetAt(idx)
            && let Ok(rec) = device_info_to_record(&info, transport)
            && !out.iter().any(|existing| {
                existing.winrt_id == rec.winrt_id && existing.transport == rec.transport
            })
        {
            out.push(rec);
        }
    }
    Ok(())
}

fn device_info_to_record(
    info: &DeviceInformation,
    transport: PhysicalTransport,
) -> Result<WinRtBluetoothDeviceRecord> {
    let winrt_id = info
        .Id()
        .map_err(|e| SystemCoreError::PlatformError {
            operation: "DeviceInformation::Id".to_string(),
            detail: e.to_string(),
        })?
        .to_string_lossy();
    let name = info
        .Name()
        .map(|s| s.to_string_lossy())
        .unwrap_or_else(|_| "Bluetooth Device".to_string());

    let pairing = info.Pairing().ok();
    let mut is_paired = pairing
        .as_ref()
        .and_then(|p| p.IsPaired().ok())
        .unwrap_or(false);
    let can_pair = pairing
        .as_ref()
        .and_then(|p| p.CanPair().ok())
        .unwrap_or(false);

    let mut connected = None;
    let mut container_id = None;
    let mut address_hint = None;
    let mut keyboard_evidence = Vec::new();
    let mut is_keyboard_candidate = false;

    if let Ok(props) = info.Properties() {
        let paired_key = HSTRING::from("System.Devices.Aep.IsPaired");
        if props.HasKey(&paired_key).unwrap_or(false)
            && let Ok(val) = props.Lookup(&paired_key)
            && let Ok(pv) = val.cast::<windows::Foundation::IPropertyValue>()
            && let Ok(b) = pv.GetBoolean()
        {
            is_paired = is_paired || b;
        }

        let conn_key = HSTRING::from("System.Devices.Aep.IsConnected");
        if props.HasKey(&conn_key).unwrap_or(false)
            && let Ok(val) = props.Lookup(&conn_key)
            && let Ok(pv) = val.cast::<windows::Foundation::IPropertyValue>()
            && let Ok(b) = pv.GetBoolean()
        {
            connected = Some(b);
        }

        let cont_key = HSTRING::from("System.Devices.Aep.ContainerId");
        if props.HasKey(&cont_key).unwrap_or(false)
            && let Ok(val) = props.Lookup(&cont_key)
            && let Ok(pv) = val.cast::<windows::Foundation::IPropertyValue>()
            && let Ok(guid) = pv.GetGuid()
        {
            container_id = Some(format_guid(&guid));
        }

        let addr_key = HSTRING::from("System.Devices.Aep.DeviceAddress");
        if props.HasKey(&addr_key).unwrap_or(false)
            && let Ok(val) = props.Lookup(&addr_key)
            && let Ok(pv) = val.cast::<windows::Foundation::IPropertyValue>()
            && let Ok(s) = pv.GetString()
        {
            let raw = s.to_string_lossy();
            if !raw.is_empty() {
                address_hint = Some(raw);
            }
        }

        let cat_key = HSTRING::from("System.Devices.Aep.Category");
        if props.HasKey(&cat_key).unwrap_or(false)
            && let Ok(val) = props.Lookup(&cat_key)
            && let Ok(pv) = val.cast::<windows::Foundation::IPropertyValue>()
            && let Ok(s) = pv.GetString()
        {
            let cat = s.to_string_lossy();
            if cat.to_ascii_lowercase().contains("keyboard") {
                is_keyboard_candidate = true;
                keyboard_evidence.push(format!("AEP category={cat}"));
            }
        }
    }

    let paired = if is_paired {
        PairingState::Paired
    } else if can_pair {
        PairingState::Unpaired
    } else {
        PairingState::Unknown
    };

    let lower_name = name.to_ascii_lowercase();
    if lower_name.contains("keyboard")
        || lower_name.contains("kbd")
        || lower_name.contains("keypad")
    {
        is_keyboard_candidate = true;
        keyboard_evidence.push("Display name suggests keyboard (hint only)".to_string());
    }

    if address_hint.is_none() {
        address_hint = extract_bt_address_from_winrt_id(&winrt_id);
    } else if let Some(addr) = address_hint.take() {
        address_hint = normalize_bt_address_hex(&addr);
    }

    Ok(WinRtBluetoothDeviceRecord {
        winrt_id,
        name,
        transport,
        paired,
        can_pair,
        connected,
        container_id,
        address_hint,
        is_keyboard_candidate,
        keyboard_evidence,
    })
}

/// Inspects a user-selected Bluetooth Classic device using `BluetoothDevice::FromIdAsync`.
/// Reads connection status, Class of Device, and cached RFCOMM service UUID metadata only.
pub fn inspect_bluetooth_classic_device(
    winrt_id: &str,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<BluetoothInspectionSnapshot> {
    let id = winrt_id.to_string();
    run_winrt_bounded(
        "inspect_bluetooth_classic_device",
        timeout,
        cancel,
        move || {
            let h_id = HSTRING::from(id.as_str());
            let op = BluetoothDevice::FromIdAsync(&h_id).map_err(|e| {
                SystemCoreError::PlatformError {
                    operation: "BluetoothDevice::FromIdAsync".to_string(),
                    detail: e.to_string(),
                }
            })?;
            let device = op.join().map_err(|e| {
                try_cancel_async(&op);
                SystemCoreError::DeviceNotFound(format!(
                    "Bluetooth Classic device unavailable: {e}"
                ))
            })?;

            Ok(inspect_classic_device_handle(&device))
        },
    )
}

/// Fallback Classic inspection via 48-bit Bluetooth radio address (`FromBluetoothAddressAsync`),
/// keeping the raw address strictly inside the backend without exposing it in public DTOs.
pub fn inspect_bluetooth_classic_device_by_address(
    address: u64,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<BluetoothInspectionSnapshot> {
    run_winrt_bounded(
        "inspect_bluetooth_classic_device_by_address",
        timeout,
        cancel,
        move || {
            let op = BluetoothDevice::FromBluetoothAddressAsync(address).map_err(|e| {
                SystemCoreError::PlatformError {
                    operation: "BluetoothDevice::FromBluetoothAddressAsync".to_string(),
                    detail: e.to_string(),
                }
            })?;
            let device = op.join().map_err(|e| {
                try_cancel_async(&op);
                SystemCoreError::DeviceNotFound(format!(
                    "Bluetooth Classic device unavailable by address: {e}"
                ))
            })?;

            Ok(inspect_classic_device_handle(&device))
        },
    )
}

fn inspect_classic_device_handle(device: &BluetoothDevice) -> BluetoothInspectionSnapshot {
    let connected = device
        .ConnectionStatus()
        .ok()
        .map(|s| s == BluetoothConnectionStatus::Connected);

    let mut keyboard_evidence = Vec::new();
    let mut is_keyboard = false;
    if let Ok(cod) = device.ClassOfDevice()
        && let Ok(raw) = cod.RawValue()
    {
        // Bluetooth CoD Major Device Class 5 = Peripheral (bits 12..8), Minor bit 6 (0x40) = Keyboard
        let major = (raw >> 8) & 0x1F;
        let minor = raw & 0xFC;
        if major == 5 && (minor & 0x40) != 0 {
            is_keyboard = true;
            keyboard_evidence.push(format!(
                "Bluetooth ClassOfDevice=0x{raw:06X} (Peripheral/Keyboard)"
            ));
        }
    }

    let rfcomm_service_uuids = Vec::new();
    let notes = vec![
        "Bluetooth Classic inspection is read-only; HID keyboard input remains managed by Windows."
            .to_string(),
        "Classic HID keyboards expose Windows PnP/HID collections and DEVPKEY_Bluetooth_Battery when available."
            .to_string(),
    ];

    BluetoothInspectionSnapshot {
        transport: PhysicalTransport::BluetoothClassic,
        paired: PairingState::Paired,
        connected,
        is_keyboard_candidate: is_keyboard,
        keyboard_evidence,
        gatt_services: Vec::new(),
        battery_percent: TelemetryValue::unavailable(
            "Bluetooth Classic battery is read from Windows PnP DEVPKEY_Bluetooth_Battery when exposed",
        ),
        device_info: None,
        hid_service_present: false,
        hid_access_outcome: None,
        rfcomm_service_uuids,
        notes,
    }
}

/// Inspects a user-selected Bluetooth LE device using `BluetoothLEDevice::FromIdAsync`.
/// Reads GATT service/characteristic metadata and ONLY allowlisted standard characteristics
/// (Battery Service `180F/2A19` and Device Information Service `180A` excluding Serial Number).
/// Never writes CCCDs or reads arbitrary vendor characteristics.
pub fn inspect_bluetooth_le_device(
    winrt_id: &str,
    allow_uncached: bool,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<BluetoothInspectionSnapshot> {
    let id = winrt_id.to_string();
    run_winrt_bounded("inspect_bluetooth_le_device", timeout, cancel, move || {
        let h_id = HSTRING::from(id.as_str());
        let op =
            BluetoothLEDevice::FromIdAsync(&h_id).map_err(|e| SystemCoreError::PlatformError {
                operation: "BluetoothLEDevice::FromIdAsync".to_string(),
                detail: e.to_string(),
            })?;
        let device = op.join().map_err(|e| {
            try_cancel_async(&op);
            SystemCoreError::DeviceNotFound(format!("Bluetooth LE device unavailable: {e}"))
        })?;

        inspect_le_device_handle(&device, allow_uncached)
    })
}

/// Fallback BLE inspection via 48-bit Bluetooth address (`BluetoothLEDevice::FromBluetoothAddressAsync`),
/// used when PnP exposes the device address even if WinRT AssociationEndpoint correlation was missing.
pub fn inspect_bluetooth_le_device_by_address(
    address: u64,
    allow_uncached: bool,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<BluetoothInspectionSnapshot> {
    run_winrt_bounded(
        "inspect_bluetooth_le_device_by_address",
        timeout,
        cancel,
        move || {
            let op = BluetoothLEDevice::FromBluetoothAddressAsync(address).map_err(|e| {
                SystemCoreError::PlatformError {
                    operation: "BluetoothLEDevice::FromBluetoothAddressAsync".to_string(),
                    detail: e.to_string(),
                }
            })?;
            let device = op.join().map_err(|e| {
                try_cancel_async(&op);
                SystemCoreError::DeviceNotFound(format!(
                    "Bluetooth LE device unavailable by address: {e}"
                ))
            })?;

            inspect_le_device_handle(&device, allow_uncached)
        },
    )
}

fn inspect_le_device_handle(
    device: &BluetoothLEDevice,
    allow_uncached: bool,
) -> Result<BluetoothInspectionSnapshot> {
    let connected = device
        .ConnectionStatus()
        .ok()
        .map(|s| s == BluetoothConnectionStatus::Connected);

    let mut is_keyboard = false;
    let mut keyboard_evidence = Vec::new();
    if let Ok(appearance) = device.Appearance()
        && let Ok(raw_app) = appearance.RawValue()
    {
        // Bluetooth SIG Appearance 0x03C1 = Keyboard, 0x03C0 = Generic HID
        if raw_app == 0x03C1 {
            is_keyboard = true;
            keyboard_evidence.push("BLE Appearance 0x03C1 (Keyboard)".to_string());
        } else if raw_app == 0x03C0 {
            keyboard_evidence.push("BLE Appearance 0x03C0 (Generic HID)".to_string());
        }
    }

    let cache_mode = if allow_uncached {
        BluetoothCacheMode::Uncached
    } else {
        BluetoothCacheMode::Cached
    };
    let from_cache = !allow_uncached;

    let svc_op = device
        .GetGattServicesWithCacheModeAsync(cache_mode)
        .map_err(|e| SystemCoreError::PlatformError {
            operation: "BluetoothLEDevice::GetGattServicesWithCacheModeAsync".to_string(),
            detail: e.to_string(),
        })?;
    let svc_result = svc_op.join().map_err(|e| {
        try_cancel_async(&svc_op);
        SystemCoreError::PlatformError {
            operation: "GetGattServicesWithCacheModeAsync::join".to_string(),
            detail: e.to_string(),
        }
    })?;

    let root_outcome = svc_result
        .Status()
        .map(map_gatt_status)
        .unwrap_or(GattCommunicationOutcome::ProtocolError);

    let mut gatt_services = Vec::new();
    let mut battery_percent = TelemetryValue::unavailable(
        "Standard Battery Service (0x180F / 0x2A19) not accessible or not exposed",
    );
    let mut device_info = StandardDeviceInformation::default();
    let mut has_device_info = false;
    let mut hid_service_present = false;
    let mut hid_access_outcome = None;
    let mut notes = vec![format!(
        "GATT discovery mode: {} (root status: {:?})",
        if from_cache {
            "Cached"
        } else {
            "Uncached (Deep Standard Inspect)"
        },
        root_outcome
    )];

    if root_outcome == GattCommunicationOutcome::Success
        && let Ok(services) = svc_result.Services()
    {
        let svc_count = services.Size().unwrap_or(0);
        for i in 0..svc_count {
            let Ok(svc) = services.GetAt(i) else {
                continue;
            };
            let uuid = svc
                .Uuid()
                .map(|g| normalize_bluetooth_uuid(&format_guid(&g)))
                .unwrap_or_default();
            let (standard_name, is_standard) = classify_standard_gatt_service(&uuid);

            if uuid == BLE_HID_SERVICE_UUID {
                hid_service_present = true;
                is_keyboard = true;
                keyboard_evidence.push("GATT HID over GATT Service (0x1812) present".to_string());
            }

            let mut char_summaries = Vec::new();
            let mut svc_outcome = GattCommunicationOutcome::Success;

            if let Ok(char_op) = svc.GetCharacteristicsWithCacheModeAsync(cache_mode)
                && let Ok(char_res) = char_op.join()
            {
                svc_outcome = char_res
                    .Status()
                    .map(map_gatt_status)
                    .unwrap_or(GattCommunicationOutcome::ProtocolError);
                if uuid == BLE_HID_SERVICE_UUID {
                    hid_access_outcome = Some(svc_outcome);
                }

                if svc_outcome == GattCommunicationOutcome::Success
                    && let Ok(chars) = char_res.Characteristics()
                {
                    let char_count = chars.Size().unwrap_or(0);
                    for j in 0..char_count {
                        let Ok(ch) = chars.GetAt(j) else {
                            continue;
                        };
                        let ch_uuid = ch
                            .Uuid()
                            .map(|g| normalize_bluetooth_uuid(&format_guid(&g)))
                            .unwrap_or_default();
                        let props = read_char_properties(&ch);

                        let mut ch_outcome = GattCommunicationOutcome::Success;

                        // Strictly allowlisted standard reads ONLY:
                        if uuid == BLE_BATTERY_SERVICE_UUID
                            && ch_uuid == BLE_BATTERY_LEVEL_CHAR_UUID
                            && props.read
                        {
                            let (status, bytes) = read_gatt_characteristic_bytes(&ch, cache_mode);
                            ch_outcome = status;
                            battery_percent = validate_standard_battery_read(
                                &uuid, &ch_uuid, status, &bytes, from_cache,
                            );
                        } else if uuid == BLE_DEVICE_INFO_SERVICE_UUID && props.read {
                            if ch_uuid == "00002a29-0000-1000-8000-00805f9b34fb" {
                                let (status, bytes) =
                                    read_gatt_characteristic_bytes(&ch, cache_mode);
                                ch_outcome = status;
                                if status == GattCommunicationOutcome::Success {
                                    device_info.manufacturer = sanitize_utf8_field(&bytes);
                                    has_device_info = true;
                                }
                            } else if ch_uuid == "00002a24-0000-1000-8000-00805f9b34fb" {
                                let (status, bytes) =
                                    read_gatt_characteristic_bytes(&ch, cache_mode);
                                ch_outcome = status;
                                if status == GattCommunicationOutcome::Success {
                                    device_info.model_number = sanitize_utf8_field(&bytes);
                                    has_device_info = true;
                                }
                            } else if ch_uuid == "00002a26-0000-1000-8000-00805f9b34fb" {
                                let (status, bytes) =
                                    read_gatt_characteristic_bytes(&ch, cache_mode);
                                ch_outcome = status;
                                if status == GattCommunicationOutcome::Success {
                                    device_info.firmware_revision = sanitize_utf8_field(&bytes);
                                    has_device_info = true;
                                }
                            } else if ch_uuid == "00002a27-0000-1000-8000-00805f9b34fb" {
                                let (status, bytes) =
                                    read_gatt_characteristic_bytes(&ch, cache_mode);
                                ch_outcome = status;
                                if status == GattCommunicationOutcome::Success {
                                    device_info.hardware_revision = sanitize_utf8_field(&bytes);
                                    has_device_info = true;
                                }
                            } else if ch_uuid == "00002a50-0000-1000-8000-00805f9b34fb" {
                                let (status, bytes) =
                                    read_gatt_characteristic_bytes(&ch, cache_mode);
                                ch_outcome = status;
                                if status == GattCommunicationOutcome::Success
                                    && let Some((src, vid, pid, ver)) = parse_ble_pnp_id(&bytes)
                                {
                                    device_info.pnp_vendor_id_source = Some(src);
                                    device_info.pnp_vid = Some(vid);
                                    device_info.pnp_pid = Some(pid);
                                    device_info.pnp_version = Some(ver);
                                    has_device_info = true;
                                }
                            }
                        }

                        char_summaries.push(GattCharacteristicSummary {
                            uuid: ch_uuid,
                            properties: props,
                            descriptor_uuids: Vec::new(),
                            access_outcome: ch_outcome,
                        });
                    }
                }
            }

            gatt_services.push(GattServiceSummary {
                uuid,
                standard_name,
                is_standard,
                access_outcome: svc_outcome,
                characteristics: char_summaries,
            });
        }
        let vendor_count = gatt_services.iter().filter(|s| !s.is_standard).count();
        notes.push(format!(
            "Inspected {} GATT service(s) ({vendor_count} non-standard/vendor service(s)).",
            gatt_services.len()
        ));
    } else if root_outcome != GattCommunicationOutcome::Success {
        notes.push(format!(
                "GATT service discovery returned {root_outcome:?}; services may be unreachable, sleeping, or restricted by Windows."
            ));
    }

    Ok(BluetoothInspectionSnapshot {
        transport: PhysicalTransport::BluetoothLe,
        paired: PairingState::Paired,
        connected,
        is_keyboard_candidate: is_keyboard,
        keyboard_evidence,
        gatt_services,
        battery_percent,
        device_info: if has_device_info {
            Some(device_info)
        } else {
            None
        },
        hid_service_present,
        hid_access_outcome,
        rfcomm_service_uuids: Vec::new(),
        notes,
    })
}

fn read_char_properties(ch: &GattCharacteristic) -> GattCharacteristicProperties {
    let flags = ch
        .CharacteristicProperties()
        .unwrap_or(WinRtGattProps::None);
    GattCharacteristicProperties {
        read: flags.contains(WinRtGattProps::Read),
        write: flags.contains(WinRtGattProps::Write),
        write_without_response: flags.contains(WinRtGattProps::WriteWithoutResponse),
        notify: flags.contains(WinRtGattProps::Notify),
        indicate: flags.contains(WinRtGattProps::Indicate),
    }
}

fn read_gatt_characteristic_bytes(
    ch: &GattCharacteristic,
    cache_mode: BluetoothCacheMode,
) -> (GattCommunicationOutcome, Vec<u8>) {
    let Ok(op) = ch.ReadValueWithCacheModeAsync(cache_mode) else {
        return (GattCommunicationOutcome::ProtocolError, Vec::new());
    };
    let Ok(res) = op.join() else {
        try_cancel_async(&op);
        return (GattCommunicationOutcome::Unreachable, Vec::new());
    };
    let status = res
        .Status()
        .map(map_gatt_status)
        .unwrap_or(GattCommunicationOutcome::ProtocolError);
    if status != GattCommunicationOutcome::Success {
        return (status, Vec::new());
    }
    let Ok(buffer) = res.Value() else {
        return (GattCommunicationOutcome::ProtocolError, Vec::new());
    };
    let Ok(len) = buffer.Length() else {
        return (GattCommunicationOutcome::ProtocolError, Vec::new());
    };
    if len == 0 || len > 512 {
        return (GattCommunicationOutcome::ProtocolError, Vec::new());
    }
    let Ok(reader) = DataReader::FromBuffer(&buffer) else {
        return (GattCommunicationOutcome::ProtocolError, Vec::new());
    };
    let mut bytes = vec![0u8; len as usize];
    if reader.ReadBytes(&mut bytes).is_err() {
        return (GattCommunicationOutcome::ProtocolError, Vec::new());
    }
    (GattCommunicationOutcome::Success, bytes)
}

fn sanitize_utf8_field(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes)
        .trim_matches('\0')
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(128)
        .collect::<String>();
    if text.is_empty() { None } else { Some(text) }
}

fn map_gatt_status(status: GattCommunicationStatus) -> GattCommunicationOutcome {
    match status {
        GattCommunicationStatus::Success => GattCommunicationOutcome::Success,
        GattCommunicationStatus::Unreachable => GattCommunicationOutcome::Unreachable,
        GattCommunicationStatus::ProtocolError => GattCommunicationOutcome::ProtocolError,
        GattCommunicationStatus::AccessDenied => GattCommunicationOutcome::AccessDenied,
        _ => GattCommunicationOutcome::ProtocolError,
    }
}

fn classify_standard_gatt_service(uuid: &str) -> (Option<String>, bool) {
    match uuid {
        "00001800-0000-1000-8000-00805f9b34fb" => (Some("Generic Access".to_string()), true),
        "00001801-0000-1000-8000-00805f9b34fb" => (Some("Generic Attribute".to_string()), true),
        BLE_DEVICE_INFO_SERVICE_UUID => (Some("Device Information".to_string()), true),
        BLE_BATTERY_SERVICE_UUID => (Some("Battery Service".to_string()), true),
        BLE_HID_SERVICE_UUID => (Some("HID over GATT (HOGP)".to_string()), true),
        "00001813-0000-1000-8000-00805f9b34fb" => (Some("Scan Parameters".to_string()), true),
        _ => (None, false),
    }
}

fn format_guid(g: &GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7],
    )
}

fn normalize_bt_address_hex(raw: &str) -> Option<String> {
    let hex: String = raw
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if hex.len() == 12 { Some(hex) } else { None }
}

fn extract_bt_address_from_winrt_id(winrt_id: &str) -> Option<String> {
    let tail = winrt_id.rsplit('-').next()?;
    normalize_bt_address_hex(tail)
}
