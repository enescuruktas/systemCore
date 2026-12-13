use crate::layout::tkl_87_ansi_layout;
use crate::model::{PerKeyColorEntry, RgbColor};
use system_discovery::{AudioLevels, CpuLoadSample};

const LAYOUT_MAX_X: f32 = 18.25;

/// Renders 87 TKL per-key equalizer columns driven by 8 WASAPI audio energy bands.
pub fn render_music_reactive_entries(
    levels: &AudioLevels,
    accent: RgbColor,
) -> Vec<PerKeyColorEntry> {
    let layout = tkl_87_ansi_layout();
    let silent = levels.peak <= 0.005 && levels.rms <= 0.005;
    let row_thresholds = [0.85f32, 0.68, 0.50, 0.34, 0.18, 0.03];

    layout
        .into_iter()
        .map(|key| {
            if silent {
                return PerKeyColorEntry {
                    key_id: key.id,
                    color: RgbColor { r: 2, g: 4, b: 8 },
                };
            }
            let col = ((key.x / LAYOUT_MAX_X) * 8.0).floor().clamp(0.0, 7.0) as usize;
            let energy = levels.bands[col].max(levels.rms * 0.6).clamp(0.0, 1.0);
            let threshold = row_thresholds
                .get(usize::from(key.row))
                .copied()
                .unwrap_or(1.0);
            let color = if energy >= threshold {
                let headroom = (energy - threshold).clamp(0.0, 1.0);
                let bright = (0.45 + headroom * 0.55 + levels.peak * 0.25).clamp(0.25, 1.0);
                if key.row <= 1 && levels.peak > 0.72 {
                    lerp_rgb(
                        accent,
                        RgbColor {
                            r: 255,
                            g: 255,
                            b: 255,
                        },
                        0.45,
                    )
                } else {
                    scale_rgb(accent, bright)
                }
            } else {
                RgbColor { r: 4, g: 6, b: 10 }
            };
            PerKeyColorEntry {
                key_id: key.id,
                color,
            }
        })
        .collect()
}

/// Renders an 87-key horizontal CPU load progress bar (green -> amber -> red) from `CpuLoadSample`.
pub fn render_telemetry_reactive_entries(cpu: &CpuLoadSample) -> Vec<PerKeyColorEntry> {
    let load = (cpu.total_percent / 100.0).clamp(0.0, 1.0);
    let active_color = if load < 0.45 {
        RgbColor {
            r: 20,
            g: 220,
            b: 90,
        }
    } else if load <= 0.75 {
        RgbColor {
            r: 255,
            g: 175,
            b: 20,
        }
    } else {
        RgbColor {
            r: 255,
            g: 45,
            b: 45,
        }
    };

    tkl_87_ansi_layout()
        .into_iter()
        .map(|key| {
            let x_ratio = (key.x / LAYOUT_MAX_X).clamp(0.0, 1.0);
            let color = if load > 0.01 && x_ratio <= load {
                active_color
            } else {
                RgbColor { r: 8, g: 12, b: 18 }
            };
            PerKeyColorEntry {
                key_id: key.id,
                color,
            }
        })
        .collect()
}

fn scale_rgb(c: RgbColor, factor: f32) -> RgbColor {
    let f = factor.clamp(0.0, 1.0);
    RgbColor {
        r: ((f32::from(c.r) * f).round()).clamp(0.0, 255.0) as u8,
        g: ((f32::from(c.g) * f).round()).clamp(0.0, 255.0) as u8,
        b: ((f32::from(c.b) * f).round()).clamp(0.0, 255.0) as u8,
    }
}

fn lerp_rgb(a: RgbColor, b: RgbColor, t: f32) -> RgbColor {
    let u = t.clamp(0.0, 1.0);
    let inv = 1.0 - u;
    RgbColor {
        r: (f32::from(a.r) * inv + f32::from(b.r) * u)
            .round()
            .clamp(0.0, 255.0) as u8,
        g: (f32::from(a.g) * inv + f32::from(b.g) * u)
            .round()
            .clamp(0.0, 255.0) as u8,
        b: (f32::from(a.b) * inv + f32::from(b.b) * u)
            .round()
            .clamp(0.0, 255.0) as u8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_reactive_renders_87_keys_for_silence_and_loud_signal() {
        let accent = RgbColor {
            r: 0,
            g: 200,
            b: 255,
        };
        let quiet = render_music_reactive_entries(&AudioLevels::default(), accent);
        assert_eq!(quiet.len(), 87);
        assert!(
            quiet
                .iter()
                .all(|e| e.color == RgbColor { r: 2, g: 4, b: 8 })
        );

        let loud = render_music_reactive_entries(
            &AudioLevels {
                peak: 0.9,
                rms: 0.7,
                bands: [0.95; 8],
            },
            accent,
        );
        assert_eq!(loud.len(), 87);
        let esc = loud.iter().find(|e| e.key_id == "esc").unwrap();
        assert!(esc.color.g > 150 && esc.color.b > 200);
    }

    #[test]
    fn telemetry_reactive_scales_bar_color_and_width_by_cpu_load() {
        let low = render_telemetry_reactive_entries(&CpuLoadSample {
            total_percent: 25.0,
            user_percent: 20.0,
            kernel_percent: 5.0,
        });
        assert_eq!(low.len(), 87);
        let esc = low.iter().find(|e| e.key_id == "esc").unwrap();
        let pause = low.iter().find(|e| e.key_id == "pause").unwrap();
        assert_eq!(
            esc.color,
            RgbColor {
                r: 20,
                g: 220,
                b: 90
            }
        );
        assert_eq!(pause.color, RgbColor { r: 8, g: 12, b: 18 });

        let med = render_telemetry_reactive_entries(&CpuLoadSample {
            total_percent: 60.0,
            user_percent: 50.0,
            kernel_percent: 10.0,
        });
        assert_eq!(
            med.iter().find(|e| e.key_id == "esc").unwrap().color,
            RgbColor {
                r: 255,
                g: 175,
                b: 20
            }
        );

        let high = render_telemetry_reactive_entries(&CpuLoadSample {
            total_percent: 100.0,
            user_percent: 90.0,
            kernel_percent: 10.0,
        });
        assert!(high.iter().all(|e| e.color
            == RgbColor {
                r: 255,
                g: 45,
                b: 45
            }));
    }
}
