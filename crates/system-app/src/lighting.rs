//! Device-agnostic Windows `LampArray` effect frame generators and foreground runner.
//!
//! Respects `MinUpdateInterval`, coalesces frames, stops on target change,
//! disconnect, or `IsAvailable == false`, and contains zero AULA 87-key assumptions.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Computes a smooth breathing RGB frame scaled by `brightness` (`0.0..=1.0`).
#[must_use]
pub fn compute_breathe_frame(
    lamp_count: i32,
    r: u8,
    g: u8,
    b: u8,
    brightness: f32,
    phase_rad: f32,
) -> Vec<(i32, u8, u8, u8)> {
    let count = lamp_count.max(0);
    let wave = 0.15 + 0.85 * (0.5 * (1.0 + phase_rad.sin()));
    let scale = brightness.clamp(0.0, 1.0) * wave;
    let sr = (f32::from(r) * scale).round().clamp(0.0, 255.0) as u8;
    let sg = (f32::from(g) * scale).round().clamp(0.0, 255.0) as u8;
    let sb = (f32::from(b) * scale).round().clamp(0.0, 255.0) as u8;
    (0..count).map(|idx| (idx, sr, sg, sb)).collect()
}

/// Computes a traveling wave RGB frame across arbitrary `lamp_count`.
#[must_use]
pub fn compute_wave_frame(
    lamp_count: i32,
    r: u8,
    g: u8,
    b: u8,
    brightness: f32,
    phase_rad: f32,
) -> Vec<(i32, u8, u8, u8)> {
    let count = lamp_count.max(0);
    let denom = (count.max(1)) as f32;
    let base_bright = brightness.clamp(0.0, 1.0);
    (0..count)
        .map(|idx| {
            let offset = (idx as f32 / denom) * std::f32::consts::TAU;
            let level = 0.15 + 0.85 * (0.5 * (1.0 + (phase_rad + offset).sin()));
            let scale = base_bright * level;
            (
                idx,
                (f32::from(r) * scale).round().clamp(0.0, 255.0) as u8,
                (f32::from(g) * scale).round().clamp(0.0, 255.0) as u8,
                (f32::from(b) * scale).round().clamp(0.0, 255.0) as u8,
            )
        })
        .collect()
}

/// Computes a foreground audio-reactive frame from normalized peak level (`0.0..=1.0`).
#[must_use]
pub fn compute_audio_reactive_frame(
    lamp_count: i32,
    peak_level: f32,
    r: u8,
    g: u8,
    b: u8,
    brightness: f32,
) -> Vec<(i32, u8, u8, u8)> {
    let count = lamp_count.max(0);
    let level = peak_level.clamp(0.05, 1.0) * brightness.clamp(0.0, 1.0);
    let sr = (f32::from(r) * level).round().clamp(0.0, 255.0) as u8;
    let sg = (f32::from(g) * level).round().clamp(0.0, 255.0) as u8;
    let sb = (f32::from(b) * level).round().clamp(0.0, 255.0) as u8;
    (0..count).map(|idx| (idx, sr, sg, sb)).collect()
}

/// Foreground LampArray animation / audio-reactive worker handle.
#[derive(Default)]
pub struct LampEffectRunner {
    stop_flag: Option<Arc<AtomicBool>>,
    handle: Option<JoinHandle<()>>,
}

impl LampEffectRunner {
    pub fn stop(&mut self) {
        if let Some(flag) = self.stop_flag.take() {
            flag.store(true, Ordering::SeqCst);
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }

    pub fn start_loop<F>(&mut self, interval_ms: u64, mut tick_fn: F)
    where
        F: FnMut(f32, &AtomicBool) -> bool + Send + 'static,
    {
        self.stop();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop);
        let step_ms = interval_ms.max(20);
        let handle = thread::spawn(move || {
            let mut phase = 0.0f32;
            while !stop_clone.load(Ordering::Relaxed) {
                let keep_running = tick_fn(phase, &stop_clone);
                if !keep_running {
                    break;
                }
                phase = (phase + 0.18) % std::f32::consts::TAU;
                thread::sleep(Duration::from_millis(step_ms));
            }
        });
        self.stop_flag = Some(stop);
        self.handle = Some(handle);
    }
}

impl Drop for LampEffectRunner {
    fn drop(&mut self) {
        self.stop();
    }
}
