use system_core::{Result, SystemCoreError};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::GetSystemTimes;

/// CPU utilization snapshot across user and kernel modes (`0.0..=100.0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CpuLoadSample {
    pub total_percent: f32,
    pub user_percent: f32,
    pub kernel_percent: f32,
}

/// Stateful Windows CPU load sampler backed by `GetSystemTimes`.
#[derive(Debug, Clone, Copy)]
pub struct CpuLoadSampler {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
}

impl CpuLoadSampler {
    /// Captures an initial baseline `GetSystemTimes` counter snapshot.
    pub fn new() -> Result<Self> {
        let (idle, kernel, user) = read_system_times()?;
        Ok(Self {
            prev_idle: idle,
            prev_kernel: kernel,
            prev_user: user,
        })
    }

    /// Computes CPU utilization deltas since the previous sample.
    pub fn sample(&mut self) -> Result<CpuLoadSample> {
        let (idle, kernel, user) = read_system_times()?;
        let out = compute_cpu_sample(
            (self.prev_idle, self.prev_kernel, self.prev_user),
            (idle, kernel, user),
        );
        self.prev_idle = idle;
        self.prev_kernel = kernel;
        self.prev_user = user;
        Ok(out)
    }
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}

fn read_system_times() -> Result<(u64, u64, u64)> {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: All three out-pointers are valid stack-allocated `FILETIME` structs.
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.map_err(
        |e| SystemCoreError::PlatformError {
            operation: "GetSystemTimes".to_string(),
            detail: e.to_string(),
        },
    )?;
    Ok((
        filetime_to_u64(idle),
        filetime_to_u64(kernel),
        filetime_to_u64(user),
    ))
}

/// Pure delta calculation for `GetSystemTimes` (where `kernel` includes `idle`).
pub fn compute_cpu_sample(prev: (u64, u64, u64), curr: (u64, u64, u64)) -> CpuLoadSample {
    let d_idle = curr.0.saturating_sub(prev.0);
    let d_kernel_total = curr.1.saturating_sub(prev.1);
    let d_user = curr.2.saturating_sub(prev.2);

    let total = d_kernel_total.saturating_add(d_user);
    if total == 0 {
        return CpuLoadSample {
            total_percent: 0.0,
            user_percent: 0.0,
            kernel_percent: 0.0,
        };
    }

    let d_kernel_busy = d_kernel_total.saturating_sub(d_idle);
    let busy = total.saturating_sub(d_idle);
    let scale = 100.0 / (total as f32);

    CpuLoadSample {
        total_percent: ((busy as f32) * scale).clamp(0.0, 100.0),
        user_percent: ((d_user as f32) * scale).clamp(0.0, 100.0),
        kernel_percent: ((d_kernel_busy as f32) * scale).clamp(0.0, 100.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_bounded_cpu_deltas_excluding_idle_from_kernel() {
        // kernel_total delta = 400 (includes 300 idle -> 100 kernel busy), user delta = 100, total = 500 -> 40% total.
        let s = compute_cpu_sample((1000, 2000, 500), (1300, 2400, 600));
        assert!((s.total_percent - 40.0).abs() < 0.01);
        assert!((s.user_percent - 20.0).abs() < 0.01);
        assert!((s.kernel_percent - 20.0).abs() < 0.01);

        let zero = compute_cpu_sample((10, 10, 10), (10, 10, 10));
        assert_eq!(zero.total_percent, 0.0);
    }
}
