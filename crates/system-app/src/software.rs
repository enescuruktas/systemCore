//! Desktop-only playback. The physical special-key listener is the sole trigger.
use crate::{AppError, AppResult};
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use system_core::adapter::{MacroStep, SoftwareAction};

#[derive(Default)]
pub(crate) struct Programs(Mutex<Vec<PathBuf>>, AtomicBool);

fn valid_program(path: &std::path::Path) -> bool {
    matches!(path.components().next(), Some(std::path::Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_)))
        && path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
}

impl Programs {
    /// Loads the user-approved application list once. Entries are revalidated.
    pub(crate) fn ensure_loaded(&self, store: &crate::storage::LocalAppStore) {
        if self.1.swap(true, Ordering::AcqRel) {
            return;
        }
        let loaded = store.load_programs();
        if let Ok(mut list) = self.0.lock() {
            for p in loaded
                .into_iter()
                .map(PathBuf::from)
                .filter(|p| valid_program(p))
            {
                if list.len() < 64 && !list.contains(&p) {
                    list.push(p);
                }
            }
        }
    }
}

impl crate::SystemCoreApp {
    #[cfg(windows)]
    pub fn choose_shortcut_program(&self) -> AppResult<Option<(usize, String)>> {
        let Some(path) = system_platform_windows::keyboard_output::choose_program() else {
            return Ok(None);
        };
        if !valid_program(&path) || !path.is_file() {
            return Err(AppError::InvalidRequest(
                "Yerel bir Windows uygulaması (.exe) seçin".into(),
            ));
        }
        self.shortcut.programs.ensure_loaded(self.store());
        let label = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let mut list = self
            .shortcut
            .programs
            .0
            .lock()
            .map_err(|_| AppError::Platform("Uygulama seçici kullanılamıyor".into()))?;
        let id = match list
            .iter()
            .position(|p| p.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
        {
            Some(i) => i,
            None if list.len() >= 64 => {
                return Err(AppError::InvalidRequest(
                    "En fazla 64 uygulama kaydedilebilir".into(),
                ));
            }
            None => {
                list.push(path);
                list.len() - 1
            }
        };
        let saved: Vec<String> = list
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        drop(list);
        self.store().save_programs(&saved)?;
        Ok(Some((id, label)))
    }
}

fn vk(usage: u8) -> Option<u16> {
    Some(match usage {
        4..=29 => 0x41 + u16::from(usage - 4),
        30..=38 => 0x31 + u16::from(usage - 30),
        39 => 0x30,
        40 => 13,
        41 => 27,
        42 => 8,
        43 => 9,
        44 => 32,
        58..=69 => 0x70 + u16::from(usage - 58),
        224 => 0x11,
        225 => 0x10,
        226 => 0x12,
        227 => 0x5b,
        73 => 0x2D,
        74 => 0x24,
        75 => 0x21,
        76 => 0x2E,
        77 => 0x23,
        78 => 0x22,
        79 => 0x27,
        80 => 0x25,
        81 => 0x28,
        82 => 0x26,
        _ => return None,
    })
}
#[derive(Clone, Debug)]
enum Event {
    Key(u16, bool),
    Delay(u16),
}
fn compile(steps: &[MacroStep], repeat: u8) -> AppResult<Vec<Event>> {
    let invalid = || {
        AppError::InvalidRequest(
            "1-64 dengeli tuş adımı, 1-10 tekrar ve en fazla 30 saniye bekleme kullanın".into(),
        )
    };
    if steps.is_empty() || steps.len() > 64 || !(1..=10).contains(&repeat) {
        return Err(invalid());
    }
    let mut held = Vec::new();
    let mut events = Vec::new();
    let mut delay = 0u32;
    let mut key = false;
    for step in steps {
        match *step {
            MacroStep::DelayMs { ms } if ms > 0 => {
                delay += u32::from(ms);
                events.push(Event::Delay(ms))
            }
            MacroStep::KeyDown { hid_usage } => {
                let code = vk(hid_usage).ok_or_else(invalid)?;
                if held.contains(&code) || held.len() >= 6 {
                    return Err(invalid());
                }
                held.push(code);
                key |= hid_usage < 224;
                events.push(Event::Key(code, true))
            }
            MacroStep::KeyUp { hid_usage } => {
                let code = vk(hid_usage).ok_or_else(invalid)?;
                let pos = held.iter().position(|v| *v == code).ok_or_else(invalid)?;
                held.remove(pos);
                events.push(Event::Key(code, false))
            }
            _ => return Err(invalid()),
        }
    }
    if !key || !held.is_empty() || delay * u32::from(repeat) > 30000 {
        return Err(invalid());
    }
    Ok((0..repeat).flat_map(|_| events.clone()).collect())
}

fn play(
    events: &[Event],
    stop: &AtomicBool,
    focus: impl Fn() -> usize,
    send: impl Fn(u16, bool) -> bool,
) -> bool {
    let target = focus();
    let mut held = Vec::new();
    let success = events.iter().all(|ev| {
        if stop.load(Ordering::Acquire) || target == 0 || target != focus() {
            return false;
        }
        match *ev {
            Event::Delay(ms) => {
                let end = Instant::now() + Duration::from_millis(ms.into());
                while Instant::now() < end {
                    if stop.load(Ordering::Acquire) || target != focus() {
                        return false;
                    }
                    std::thread::sleep(
                        Duration::from_millis(10)
                            .min(end.saturating_duration_since(Instant::now())),
                    );
                }
                true
            }
            Event::Key(k, down) => {
                if !send(k, down) {
                    return false;
                }
                if down {
                    held.push(k)
                } else {
                    held.retain(|v| *v != k)
                }
                true
            }
        }
    });
    for k in held.into_iter().rev() {
        send(k, false);
    }
    success
}

pub(crate) type Action = Arc<dyn Fn(&AtomicBool) -> bool + Send + Sync>;
impl Programs {
    pub(crate) fn prepare(
        &self,
        action: &SoftwareAction,
        power: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> AppResult<Action> {
        match action {
            SoftwareAction::Power => Ok(Arc::new(move |_| power())),
            SoftwareAction::Launch { program } => {
                let path = self
                    .0
                    .lock()
                    .ok()
                    .and_then(|v| v.get(*program).cloned())
                    .filter(|p| p.is_file())
                    .ok_or_else(|| {
                        AppError::InvalidRequest(
                            "Uygulama bulunamadı. Atama için uygulamayı yeniden seçin".into(),
                        )
                    })?;
                Ok(Arc::new(move |stop| {
                    !stop.load(Ordering::Acquire)
                        && path.is_file()
                        && std::process::Command::new(&path).spawn().is_ok()
                }))
            }
            SoftwareAction::Macro { steps, repeat } => {
                let events = compile(steps, *repeat)?;
                #[cfg(windows)]
                {
                    use system_platform_windows::keyboard_output::{foreground, output_key};
                    Ok(Arc::new(move |stop| {
                        play(&events, stop, foreground, output_key)
                    }))
                }
                #[cfg(not(windows))]
                {
                    let _ = events;
                    Err(AppError::Platform("Windows gerekli".into()))
                }
            }
            SoftwareAction::ByApp { rules, fallback } => {
                if rules.len() > 16 {
                    return Err(AppError::InvalidRequest(
                        "En fazla 16 uygulama kuralı".into(),
                    ));
                }
                let leaf = |a: &SoftwareAction| -> AppResult<Action> {
                    if matches!(a, SoftwareAction::ByApp { .. }) {
                        return Err(AppError::InvalidRequest(
                            "İç içe uygulama kuralı kullanılamaz".into(),
                        ));
                    }
                    self.prepare(a, power.clone())
                };
                let mut table = Vec::new();
                for r in rules {
                    let exe = r.exe.to_ascii_lowercase();
                    if exe.is_empty()
                        || exe.len() > 64
                        || !exe.ends_with(".exe")
                        || exe.contains(['/', '\\', ':'])
                    {
                        return Err(AppError::InvalidRequest("Geçersiz uygulama adı".into()));
                    }
                    table.push((exe, leaf(&r.action)?));
                }
                let fallback = fallback.as_deref().map(leaf).transpose()?;
                #[cfg(windows)]
                {
                    Ok(Arc::new(move |stop| {
                        let current = system_platform_windows::keyboard_output::foreground_exe();
                        let chosen = current
                            .and_then(|c| table.iter().find(|(e, _)| *e == c).map(|(_, a)| a))
                            .or(fallback.as_ref());
                        chosen.is_none_or(|a| a(stop))
                    }))
                }
                #[cfg(not(windows))]
                {
                    let _ = (table, fallback);
                    Err(AppError::Platform("Windows gerekli".into()))
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use MacroStep::*;
    #[test]
    fn navigation_keys_compile_and_app_rules_are_validated() {
        for usage in 73..=82u8 {
            let steps = [KeyDown { hid_usage: usage }, KeyUp { hid_usage: usage }];
            assert!(compile(&steps, 1).is_ok(), "usage {usage}");
        }
        assert!(vk(83).is_none());
        let programs = Programs::default();
        let power: Arc<dyn Fn() -> bool + Send + Sync> = Arc::new(|| true);
        let rule = |exe: &str, action: SoftwareAction| SoftwareAction::ByApp {
            rules: vec![system_core::adapter::AppRule {
                exe: exe.into(),
                action: Box::new(action),
            }],
            fallback: None,
        };
        #[cfg(windows)]
        assert!(
            programs
                .prepare(&rule("notepad.exe", SoftwareAction::Power), power.clone())
                .is_ok()
        );
        for bad in ["..\\evil.exe", "notepad", "C:\\x\\a.exe", ""] {
            assert!(
                programs
                    .prepare(&rule(bad, SoftwareAction::Power), power.clone())
                    .is_err(),
                "{bad}"
            );
        }
        let nested = rule("a.exe", rule("b.exe", SoftwareAction::Power));
        assert!(programs.prepare(&nested, power).is_err());
    }
    #[test]
    fn balanced_chords_repeat_and_release_on_failure() {
        let chord = [
            KeyDown { hid_usage: 224 },
            KeyDown { hid_usage: 6 },
            KeyUp { hid_usage: 6 },
            KeyUp { hid_usage: 224 },
        ];
        let events = compile(&chord, 2).unwrap();
        let log = Mutex::new(Vec::new());
        assert!(play(
            &events,
            &AtomicBool::new(false),
            || 1,
            |k, d| {
                log.lock().unwrap().push((k, d));
                true
            }
        ));
        assert_eq!(log.lock().unwrap().len(), 8);
        log.lock().unwrap().clear();
        assert!(!play(
            &events,
            &AtomicBool::new(false),
            || 1,
            |k, d| {
                log.lock().unwrap().push((k, d));
                k != 67
            }
        ));
        assert_eq!(*log.lock().unwrap(), [(17, true), (67, true), (17, false)]);
        assert!(compile(&chord[..3], 1).is_err());
        assert!(compile(&chord, 11).is_err());
        assert!(compile(&[KeyUp { hid_usage: 4 }], 1).is_err());
    }
}
