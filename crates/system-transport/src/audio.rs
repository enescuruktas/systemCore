//! Narrow Windows Core Audio (`IAudioEndpointVolume`) transport boundary and mock.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use system_core::{Result, SystemCoreError};

/// OS-independent snapshot of a Core Audio render or capture endpoint's volume state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioEndpointSnapshot {
    pub endpoint_id: String,
    pub data_flow: String,
    pub label: String,
    pub volume_scalar: f32,
    pub muted: bool,
    pub hardware_volume_supported: bool,
    pub hardware_mute_supported: bool,
    pub active: bool,
}

/// Narrow transport trait for reading and setting volume/mute on a selected Core Audio endpoint.
pub trait AudioControlTransport: Send {
    fn read_volume(&mut self, endpoint_id: &str) -> Result<AudioEndpointSnapshot>;
    fn set_volume(&mut self, endpoint_id: &str, scalar: f32) -> Result<AudioEndpointSnapshot>;
    fn set_mute(&mut self, endpoint_id: &str, muted: bool) -> Result<AudioEndpointSnapshot>;
    fn sample_output_peak(&mut self) -> Result<f32> {
        Ok(0.25)
    }
}

/// Real Windows Core Audio transport backed by `system-platform-windows::audio`.
#[cfg(windows)]
#[derive(Debug, Default)]
pub struct WindowsAudioTransport;

#[cfg(windows)]
impl From<system_platform_windows::AudioEndpointVolumeState> for AudioEndpointSnapshot {
    fn from(s: system_platform_windows::AudioEndpointVolumeState) -> Self {
        Self {
            endpoint_id: s.endpoint_id,
            data_flow: s.data_flow,
            label: s.label,
            volume_scalar: s.volume_scalar,
            muted: s.muted,
            hardware_volume_supported: s.hardware_volume_supported,
            hardware_mute_supported: s.hardware_mute_supported,
            active: s.active,
        }
    }
}

#[cfg(windows)]
impl AudioControlTransport for WindowsAudioTransport {
    fn read_volume(&mut self, endpoint_id: &str) -> Result<AudioEndpointSnapshot> {
        system_platform_windows::read_audio_endpoint_volume(endpoint_id).map(Into::into)
    }

    fn set_volume(&mut self, endpoint_id: &str, scalar: f32) -> Result<AudioEndpointSnapshot> {
        system_platform_windows::set_audio_endpoint_volume(endpoint_id, scalar).map(Into::into)
    }

    fn set_mute(&mut self, endpoint_id: &str, muted: bool) -> Result<AudioEndpointSnapshot> {
        system_platform_windows::set_audio_endpoint_mute(endpoint_id, muted).map(Into::into)
    }

    fn sample_output_peak(&mut self) -> Result<f32> {
        system_platform_windows::sample_default_render_loopback_peak()
    }
}

/// Deterministic mock Core Audio transport for multi-endpoint isolation and read-back tests.
#[derive(Debug, Default)]
pub struct MockAudioTransport {
    pub endpoints: BTreeMap<String, AudioEndpointSnapshot>,
    pub write_calls: AtomicUsize,
}

impl MockAudioTransport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_endpoint(&mut self, snap: AudioEndpointSnapshot) {
        self.endpoints.insert(snap.endpoint_id.clone(), snap);
    }

    pub fn total_write_calls(&self) -> usize {
        self.write_calls.load(Ordering::Relaxed)
    }
}

impl AudioControlTransport for MockAudioTransport {
    fn read_volume(&mut self, endpoint_id: &str) -> Result<AudioEndpointSnapshot> {
        self.endpoints.get(endpoint_id).cloned().ok_or_else(|| {
            SystemCoreError::DeviceNotFound(format!(
                "Mock audio endpoint '{endpoint_id}' not found"
            ))
        })
    }

    fn set_volume(&mut self, endpoint_id: &str, scalar: f32) -> Result<AudioEndpointSnapshot> {
        self.write_calls.fetch_add(1, Ordering::Relaxed);
        let ep = self.endpoints.get_mut(endpoint_id).ok_or_else(|| {
            SystemCoreError::DeviceNotFound(format!(
                "Mock audio endpoint '{endpoint_id}' not found"
            ))
        })?;
        ep.volume_scalar = scalar.clamp(0.0, 1.0);
        Ok(ep.clone())
    }

    fn set_mute(&mut self, endpoint_id: &str, muted: bool) -> Result<AudioEndpointSnapshot> {
        self.write_calls.fetch_add(1, Ordering::Relaxed);
        let ep = self.endpoints.get_mut(endpoint_id).ok_or_else(|| {
            SystemCoreError::DeviceNotFound(format!(
                "Mock audio endpoint '{endpoint_id}' not found"
            ))
        })?;
        ep.muted = muted;
        Ok(ep.clone())
    }
}
