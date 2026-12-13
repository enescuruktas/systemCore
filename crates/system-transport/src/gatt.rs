//! Narrow, read-only Bluetooth Classic / GATT inspection transport boundary
//! and deterministic mock for offline testing.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use system_core::{BluetoothInspectionSnapshot, PhysicalTransport, Result, SystemCoreError};

/// Read-only inspection channel for user-selected Bluetooth Classic and LE devices.
pub trait GattReadOnlyTransport: Send {
    fn inspect_selected_bluetooth_device(
        &mut self,
        transport: PhysicalTransport,
        backend_id: &str,
        allow_uncached: bool,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<BluetoothInspectionSnapshot>;

    /// Fallback read-only inspection via backend-only 48-bit Bluetooth radio address
    /// (`BluetoothLEDevice::FromBluetoothAddressAsync` / `BluetoothDevice::FromBluetoothAddressAsync`).
    fn inspect_selected_bluetooth_by_address(
        &mut self,
        transport: PhysicalTransport,
        address: u64,
        _allow_uncached: bool,
        _timeout: Duration,
        _cancel: &AtomicBool,
    ) -> Result<BluetoothInspectionSnapshot> {
        Err(SystemCoreError::DeviceNotFound(format!(
            "Address-based Bluetooth inspection not implemented for {transport} ({address:012x})"
        )))
    }
}

/// Real Windows WinRT implementation backed by `system-platform-windows::bluetooth`.
#[cfg(windows)]
#[derive(Debug, Default)]
pub struct WindowsGattTransport;

#[cfg(windows)]
impl GattReadOnlyTransport for WindowsGattTransport {
    fn inspect_selected_bluetooth_device(
        &mut self,
        transport: PhysicalTransport,
        backend_id: &str,
        allow_uncached: bool,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<BluetoothInspectionSnapshot> {
        match transport {
            PhysicalTransport::BluetoothLe => system_platform_windows::inspect_bluetooth_le_device(
                backend_id,
                allow_uncached,
                timeout,
                cancel,
            ),
            PhysicalTransport::BluetoothClassic => {
                system_platform_windows::inspect_bluetooth_classic_device(
                    backend_id, timeout, cancel,
                )
            }
            other => Err(SystemCoreError::InvalidArgument(format!(
                "GATT/Bluetooth inspection called with non-Bluetooth transport: {other}"
            ))),
        }
    }

    fn inspect_selected_bluetooth_by_address(
        &mut self,
        transport: PhysicalTransport,
        address: u64,
        allow_uncached: bool,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<BluetoothInspectionSnapshot> {
        match transport {
            PhysicalTransport::BluetoothLe => {
                system_platform_windows::inspect_bluetooth_le_device_by_address(
                    address,
                    allow_uncached,
                    timeout,
                    cancel,
                )
            }
            PhysicalTransport::BluetoothClassic => {
                system_platform_windows::inspect_bluetooth_classic_device_by_address(
                    address, timeout, cancel,
                )
            }
            other => Err(SystemCoreError::InvalidArgument(format!(
                "Address-based Bluetooth inspection called with non-Bluetooth transport: {other}"
            ))),
        }
    }
}

/// Deterministic mock GATT/Bluetooth inspection transport for synthetic testing.
#[derive(Debug, Default)]
pub struct MockGattTransport {
    pub snapshots: BTreeMap<String, BluetoothInspectionSnapshot>,
    pub address_snapshots: BTreeMap<u64, BluetoothInspectionSnapshot>,
    pub forced_error: Option<String>,
    pub force_timeout: bool,
    pub inspect_calls: AtomicUsize,
    pub uncached_calls: AtomicUsize,
    pub vendor_write_attempts: AtomicUsize,
}

impl MockGattTransport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_snapshot(
        &mut self,
        backend_id: impl Into<String>,
        snap: BluetoothInspectionSnapshot,
    ) {
        self.snapshots.insert(backend_id.into(), snap);
    }

    pub fn insert_address_snapshot(&mut self, address: u64, snap: BluetoothInspectionSnapshot) {
        self.address_snapshots.insert(address, snap);
    }

    pub fn total_inspect_calls(&self) -> usize {
        self.inspect_calls.load(Ordering::Relaxed)
    }

    pub fn total_uncached_calls(&self) -> usize {
        self.uncached_calls.load(Ordering::Relaxed)
    }

    pub fn total_vendor_write_attempts(&self) -> usize {
        self.vendor_write_attempts.load(Ordering::Relaxed)
    }
}

impl GattReadOnlyTransport for MockGattTransport {
    fn inspect_selected_bluetooth_device(
        &mut self,
        _transport: PhysicalTransport,
        backend_id: &str,
        allow_uncached: bool,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<BluetoothInspectionSnapshot> {
        self.inspect_calls.fetch_add(1, Ordering::Relaxed);
        if allow_uncached {
            self.uncached_calls.fetch_add(1, Ordering::Relaxed);
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(SystemCoreError::Cancelled(
                "Mock GATT inspection cancelled".to_string(),
            ));
        }
        if self.force_timeout {
            return Err(SystemCoreError::Timeout {
                timeout_ms: timeout.as_millis() as u64,
                context: "Mock GATT inspection timed out".to_string(),
            });
        }
        if let Some(msg) = &self.forced_error {
            return Err(SystemCoreError::AccessDenied(msg.clone()));
        }
        self.snapshots.get(backend_id).cloned().ok_or_else(|| {
            SystemCoreError::DeviceNotFound(format!(
                "No mock Bluetooth snapshot registered for '{backend_id}'"
            ))
        })
    }

    fn inspect_selected_bluetooth_by_address(
        &mut self,
        _transport: PhysicalTransport,
        address: u64,
        allow_uncached: bool,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<BluetoothInspectionSnapshot> {
        self.inspect_calls.fetch_add(1, Ordering::Relaxed);
        if allow_uncached {
            self.uncached_calls.fetch_add(1, Ordering::Relaxed);
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(SystemCoreError::Cancelled(
                "Mock GATT address inspection cancelled".to_string(),
            ));
        }
        if self.force_timeout {
            return Err(SystemCoreError::Timeout {
                timeout_ms: timeout.as_millis() as u64,
                context: "Mock GATT address inspection timed out".to_string(),
            });
        }
        if let Some(msg) = &self.forced_error {
            return Err(SystemCoreError::AccessDenied(msg.clone()));
        }
        self.address_snapshots
            .get(&address)
            .cloned()
            .ok_or_else(|| {
                SystemCoreError::DeviceNotFound(format!(
                    "No mock Bluetooth snapshot registered for address 0x{address:012x}"
                ))
            })
    }
}
