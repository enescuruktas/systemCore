//! Narrow Windows Dynamic Lighting (`LampArray`) transport boundary and mock.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use system_core::{Result, SystemCoreError};

/// OS-independent metadata snapshot of a Windows `LampArray` device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LampArraySnapshot {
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

/// Narrow transport trait for foreground HID `LampArray` lighting.
pub trait LampArrayTransport: Send {
    fn enumerate_arrays(
        &mut self,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Vec<LampArraySnapshot>>;

    #[allow(clippy::too_many_arguments)]
    fn set_static_color(
        &mut self,
        device_id: &str,
        r: u8,
        g: u8,
        b: u8,
        brightness: f32,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<()>;

    fn set_frame_colors(
        &mut self,
        device_id: &str,
        lamp_colors: &[(i32, u8, u8, u8)],
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<()>;
}

/// Real Windows WinRT `LampArray` transport backed by `system-platform-windows::lighting`.
#[cfg(windows)]
#[derive(Debug, Default)]
pub struct WindowsLampArrayTransport;

#[cfg(windows)]
impl From<system_platform_windows::LampArrayDeviceSummary> for LampArraySnapshot {
    fn from(s: system_platform_windows::LampArrayDeviceSummary) -> Self {
        Self {
            device_id: s.device_id,
            display_name: s.display_name,
            container_id: s.container_id,
            vid: s.vid,
            pid: s.pid,
            lamp_count: s.lamp_count,
            is_available: s.is_available,
            is_connected: s.is_connected,
            min_update_interval_ms: s.min_update_interval_ms,
            supports_virtual_keys: s.supports_virtual_keys,
            kind: s.kind,
        }
    }
}

#[cfg(windows)]
impl LampArrayTransport for WindowsLampArrayTransport {
    fn enumerate_arrays(
        &mut self,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Vec<LampArraySnapshot>> {
        system_platform_windows::enumerate_lamp_arrays(timeout, cancel)
            .map(|list| list.into_iter().map(Into::into).collect())
    }

    #[allow(clippy::too_many_arguments)]
    fn set_static_color(
        &mut self,
        device_id: &str,
        r: u8,
        g: u8,
        b: u8,
        brightness: f32,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<()> {
        system_platform_windows::set_lamp_array_static_color(
            device_id, r, g, b, brightness, timeout, cancel,
        )
    }

    fn set_frame_colors(
        &mut self,
        device_id: &str,
        lamp_colors: &[(i32, u8, u8, u8)],
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<()> {
        system_platform_windows::set_lamp_array_frame_colors(
            device_id,
            lamp_colors,
            timeout,
            cancel,
        )
    }
}

/// Deterministic mock `LampArray` transport for ownership-loss and multi-device tests.
#[derive(Debug, Default)]
pub struct MockLampArrayTransport {
    pub arrays: BTreeMap<String, LampArraySnapshot>,
    pub frames_written: AtomicUsize,
    pub last_colors: Vec<(String, u8, u8, u8)>,
}

impl MockLampArrayTransport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_array(&mut self, snap: LampArraySnapshot) {
        self.arrays.insert(snap.device_id.clone(), snap);
    }

    pub fn total_frames_written(&self) -> usize {
        self.frames_written.load(Ordering::Relaxed)
    }
}

impl LampArrayTransport for MockLampArrayTransport {
    fn enumerate_arrays(
        &mut self,
        _timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Vec<LampArraySnapshot>> {
        if cancel.load(Ordering::Relaxed) {
            return Err(SystemCoreError::Cancelled(
                "LampArray enum cancelled".into(),
            ));
        }
        Ok(self.arrays.values().cloned().collect())
    }

    #[allow(clippy::too_many_arguments)]
    fn set_static_color(
        &mut self,
        device_id: &str,
        r: u8,
        g: u8,
        b: u8,
        brightness: f32,
        _timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<()> {
        if cancel.load(Ordering::Relaxed) {
            return Err(SystemCoreError::Cancelled(
                "LampArray write cancelled".into(),
            ));
        }
        let arr = self.arrays.get(device_id).ok_or_else(|| {
            SystemCoreError::DeviceNotFound(format!("Mock LampArray '{device_id}' not found"))
        })?;
        if !arr.is_connected {
            return Err(SystemCoreError::Disconnected(
                "Mock LampArray disconnected".to_string(),
            ));
        }
        if !arr.is_available {
            return Err(SystemCoreError::AccessDenied(
                "Mock LampArray ownership lost (is_available=false)".to_string(),
            ));
        }
        let scale = brightness.clamp(0.0, 1.0);
        self.last_colors.push((
            device_id.to_string(),
            (f32::from(r) * scale).round() as u8,
            (f32::from(g) * scale).round() as u8,
            (f32::from(b) * scale).round() as u8,
        ));
        self.frames_written.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn set_frame_colors(
        &mut self,
        device_id: &str,
        lamp_colors: &[(i32, u8, u8, u8)],
        _timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<()> {
        if cancel.load(Ordering::Relaxed) {
            return Err(SystemCoreError::Cancelled(
                "LampArray frame cancelled".into(),
            ));
        }
        let arr = self.arrays.get(device_id).ok_or_else(|| {
            SystemCoreError::DeviceNotFound(format!("Mock LampArray '{device_id}' not found"))
        })?;
        if !arr.is_connected {
            return Err(SystemCoreError::Disconnected(
                "Mock LampArray disconnected".to_string(),
            ));
        }
        if !arr.is_available {
            return Err(SystemCoreError::AccessDenied(
                "Mock LampArray ownership lost (is_available=false)".to_string(),
            ));
        }
        if let Some(&(_, r, g, b)) = lamp_colors.first() {
            self.last_colors.push((device_id.to_string(), r, g, b));
        }
        self.frames_written.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}
