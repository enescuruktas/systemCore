//! Native Windows Dynamic Lighting (`Windows.Devices.Lights.LampArray`) wrapper.
//!
//! Foreground read/write control only: never alters Windows system lighting settings,
//! never installs virtual drivers, and stops immediately when `IsAvailable` becomes false.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};
use system_core::device::parse_vid_pid_from_pnp_id;
use system_core::{Result, SystemCoreError};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Devices::Lights::{LampArray, LampArrayKind};
use windows::Foundation::IPropertyValue;
use windows::UI::Color;
use windows::core::{HSTRING, Interface};
use windows_collections::IIterable;

use crate::bluetooth::WinRtGuard;

/// Public-safe summary of an enumerated Windows `LampArray` device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LampArrayDeviceSummary {
    pub device_id: String,
    pub display_name: String,
    pub container_id: Option<String>,
    pub vid: Option<u16>,
    pub pid: Option<u16>,
    pub lamp_count: i32,
    pub is_available: bool,
    pub is_connected: bool,
    pub min_update_interval_ms: u64,
    pub supports_virtual_keys: bool,
    pub kind: String,
}

fn run_lights_bounded<T, F>(
    op_name: &str,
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
            "{op_name} cancelled before start"
        )));
    }
    let (tx, rx) = mpsc::channel();
    let label = op_name.to_string();
    thread::spawn(move || {
        let res = match WinRtGuard::initialize_mta() {
            Ok(_g) => job(),
            Err(e) => Err(e),
        };
        let _ = tx.send(res);
    });
    let deadline = Instant::now() + timeout;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(SystemCoreError::Cancelled(format!("{label} cancelled")));
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(SystemCoreError::Timeout {
                timeout_ms: timeout.as_millis() as u64,
                context: label,
            });
        }
        match rx.recv_timeout((deadline - now).min(Duration::from_millis(50))) {
            Ok(r) => return r,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => {
                return Err(SystemCoreError::PlatformError {
                    operation: label,
                    detail: "LampArray worker thread exited without returning a result".to_string(),
                });
            }
        }
    }
}

/// Enumerates Windows HID LampArray devices read-only without claiming or altering system settings.
pub fn enumerate_lamp_arrays(
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<Vec<LampArrayDeviceSummary>> {
    run_lights_bounded("enumerate_lamp_arrays", timeout, cancel, || {
        let selector =
            LampArray::GetDeviceSelector().map_err(|e| SystemCoreError::PlatformError {
                operation: "LampArray::GetDeviceSelector".to_string(),
                detail: e.to_string(),
            })?;
        let additional =
            IIterable::<HSTRING>::from(vec![HSTRING::from("System.Devices.ContainerId")]);
        let op =
            DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&selector, &additional)
                .or_else(|_| DeviceInformation::FindAllAsyncAqsFilter(&selector))
                .map_err(|e| SystemCoreError::PlatformError {
                    operation: "DeviceInformation::FindAllAsync(LampArray)".to_string(),
                    detail: e.to_string(),
                })?;
        let list = op.join().map_err(|e| SystemCoreError::PlatformError {
            operation: "DeviceInformation::FindAllAsync(LampArray)::join".to_string(),
            detail: e.to_string(),
        })?;

        let count = list.Size().unwrap_or(0);
        let mut out = Vec::new();
        for idx in 0..count {
            let Ok(info) = list.GetAt(idx) else {
                continue;
            };
            let Ok(id_h) = info.Id() else {
                continue;
            };
            let device_id = id_h.to_string_lossy();
            let display_name = info
                .Name()
                .map(|s| s.to_string_lossy())
                .unwrap_or_else(|_| "LampArray Device".to_string());
            let mut container_id = None;
            if let Ok(props) = info.Properties() {
                let key = HSTRING::from("System.Devices.ContainerId");
                if props.HasKey(&key).unwrap_or(false)
                    && let Ok(val) = props.Lookup(&key)
                    && let Ok(pv) = val.cast::<IPropertyValue>()
                    && let Ok(g) = pv.GetGuid()
                {
                    container_id = Some(format!(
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
                    ));
                }
            }
            let (vid, pid) = parse_vid_pid_from_pnp_id(&device_id);
            if let Ok(arr_op) = LampArray::FromIdAsync(&id_h)
                && let Ok(arr) = arr_op.join()
            {
                let lamp_count = arr.LampCount().unwrap_or(0);
                let is_available = arr.IsAvailable().unwrap_or(false);
                let is_connected = arr.IsConnected().unwrap_or(false);
                let min_update_interval_ms = arr
                    .MinUpdateInterval()
                    .map(|ts| (ts.Duration.max(0) as u64) / 10_000)
                    .unwrap_or(16)
                    .max(1);
                let kind = match arr.LampArrayKind().ok() {
                    Some(LampArrayKind::Keyboard) => "Keyboard",
                    Some(LampArrayKind::Mouse) => "Mouse",
                    Some(LampArrayKind::Headset) => "Headset",
                    Some(LampArrayKind::Peripheral) => "Peripheral",
                    Some(LampArrayKind::Chassis) => "Chassis",
                    _ => "LampArray",
                }
                .to_string();
                let supports_virtual_keys = lamp_count > 0 && kind == "Keyboard";
                out.push(LampArrayDeviceSummary {
                    device_id,
                    display_name,
                    container_id,
                    vid,
                    pid,
                    lamp_count,
                    is_available,
                    is_connected,
                    min_update_interval_ms,
                    supports_virtual_keys,
                    kind,
                });
            }
        }
        Ok(out)
    })
}

/// Applies a uniform static color (`r, g, b` scaled by `brightness` `0.0..=1.0`) to a selected `LampArray`.
/// Verifies `IsAvailable` and `IsConnected` before writing; returns `AccessDenied` if Windows revoked control.
pub fn set_lamp_array_static_color(
    device_id: &str,
    r: u8,
    g: u8,
    b: u8,
    brightness: f32,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<()> {
    let id_str = device_id.to_string();
    let scale = brightness.clamp(0.0, 1.0);
    let sr = (f32::from(r) * scale).round().clamp(0.0, 255.0) as u8;
    let sg = (f32::from(g) * scale).round().clamp(0.0, 255.0) as u8;
    let sb = (f32::from(b) * scale).round().clamp(0.0, 255.0) as u8;

    run_lights_bounded("set_lamp_array_static_color", timeout, cancel, move || {
        let h_id = HSTRING::from(id_str.as_str());
        let op = LampArray::FromIdAsync(&h_id).map_err(|e| SystemCoreError::PlatformError {
            operation: "LampArray::FromIdAsync".to_string(),
            detail: e.to_string(),
        })?;
        let arr = op.join().map_err(|e| {
            SystemCoreError::DeviceNotFound(format!("LampArray device unavailable: {e}"))
        })?;
        if !arr.IsConnected().unwrap_or(false) {
            return Err(SystemCoreError::Disconnected(
                "LampArray device disconnected".to_string(),
            ));
        }
        if !arr.IsAvailable().unwrap_or(false) {
            return Err(SystemCoreError::AccessDenied(
                "Windows Dynamic Lighting ownership is unavailable (background or higher-priority app holds control)".to_string(),
            ));
        }
        let color = Color {
            A: 255,
            R: sr,
            G: sg,
            B: sb,
        };
        arr.SetColor(color)
            .map_err(|e| SystemCoreError::PlatformError {
                operation: "LampArray::SetColor".to_string(),
                detail: e.to_string(),
            })?;
        Ok(())
    })
}

/// Applies per-lamp colors to a selected `LampArray`, verifying `IsAvailable` first.
pub fn set_lamp_array_frame_colors(
    device_id: &str,
    lamp_colors: &[(i32, u8, u8, u8)],
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<()> {
    if lamp_colors.is_empty() {
        return Ok(());
    }
    let id_str = device_id.to_string();
    let owned = lamp_colors.to_vec();
    run_lights_bounded("set_lamp_array_frame_colors", timeout, cancel, move || {
        let h_id = HSTRING::from(id_str.as_str());
        let op = LampArray::FromIdAsync(&h_id).map_err(|e| SystemCoreError::PlatformError {
            operation: "LampArray::FromIdAsync".to_string(),
            detail: e.to_string(),
        })?;
        let arr = op.join().map_err(|e| {
            SystemCoreError::DeviceNotFound(format!("LampArray device unavailable: {e}"))
        })?;
        if !arr.IsConnected().unwrap_or(false) {
            return Err(SystemCoreError::Disconnected(
                "LampArray device disconnected".to_string(),
            ));
        }
        if !arr.IsAvailable().unwrap_or(false) {
            return Err(SystemCoreError::AccessDenied(
                "Windows Dynamic Lighting ownership lost".to_string(),
            ));
        }
        let mut colors = Vec::with_capacity(owned.len());
        let mut indices = Vec::with_capacity(owned.len());
        for (idx, r, g, b) in owned {
            indices.push(idx);
            colors.push(Color {
                A: 255,
                R: r,
                G: g,
                B: b,
            });
        }
        arr.SetColorsForIndices(&colors, &indices)
            .map_err(|e| SystemCoreError::PlatformError {
                operation: "LampArray::SetColorsForIndices".to_string(),
                detail: e.to_string(),
            })?;
        Ok(())
    })
}
