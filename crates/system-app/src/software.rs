//! Desktop-only playback. The physical special-key listener is the sole trigger.
use crate::storage::ApprovedProgram;
use crate::{AppError, AppResult};
use std::fs;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use system_core::adapter::{MacroStep, SoftwareAction};
use system_core::sha256_hex;

/// Upper bound for executable hashing to prevent unbounded memory allocation.
const MAX_EXECUTABLE_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
struct ApprovedProgramEntry {
    path: PathBuf,
    sha256: String,
}

#[derive(Default)]
pub(crate) struct Programs(Mutex<Vec<ApprovedProgramEntry>>, AtomicBool);

fn is_valid_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_temp_location(path: &Path) -> bool {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    if lower.contains(r"\appdata\local\temp\") || lower.contains(r"\windows\temp\") {
        return true;
    }
    for var in ["TEMP", "TMP"] {
        if let Some(dir) = std::env::var_os(var) {
            let mut prefix = PathBuf::from(dir).to_string_lossy().to_ascii_lowercase();
            if !prefix.ends_with('\\') {
                prefix.push('\\');
            }
            if !prefix.is_empty() && lower.starts_with(&prefix) {
                return true;
            }
        }
    }
    false
}

fn valid_program(path: &Path) -> bool {
    let mut comps = path.components();
    let has_disk_prefix = matches!(
        comps.next(),
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_))
    );
    let has_root_dir = matches!(comps.next(), Some(Component::RootDir));
    if !has_disk_prefix || !has_root_dir {
        return false;
    }
    if comps.any(|c| matches!(c, Component::ParentDir | Component::CurDir)) {
        return false;
    }
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("exe"))
        && !is_temp_location(path)
}

fn hash_executable(path: &Path) -> AppResult<String> {
    let meta = fs::symlink_metadata(path).map_err(|_| {
        AppError::InvalidRequest("Uygulama dosyası doğrulanamadı. Yeniden seçip onaylayın".into())
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(AppError::InvalidRequest(
            "Sembolik bağlantılar veya geçersiz dosyalar başlatılamaz".into(),
        ));
    }
    if meta.len() == 0 || meta.len() > MAX_EXECUTABLE_BYTES {
        return Err(AppError::InvalidRequest(
            "Uygulama dosyası boyutu güvenlik sınırları dışında".into(),
        ));
    }
    let bytes = fs::read(path).map_err(|_| {
        AppError::InvalidRequest("Uygulama dosyası okunamadı. Yeniden seçip onaylayın".into())
    })?;
    Ok(sha256_hex(&bytes))
}

fn verify_approved_entry(entry: &ApprovedProgramEntry) -> bool {
    valid_program(&entry.path)
        && is_valid_sha256_hex(&entry.sha256)
        && hash_executable(&entry.path)
            .is_ok_and(|actual| actual.eq_ignore_ascii_case(&entry.sha256))
}

impl Programs {
    /// Loads the user-approved application list once. Entries are revalidated and must carry a SHA-256 pin.
    pub(crate) fn ensure_loaded(&self, store: &crate::storage::LocalAppStore) {
        if self.1.swap(true, Ordering::AcqRel) {
            return;
        }
        let loaded = store.load_programs();
        if let Ok(mut list) = self.0.lock() {
            for item in loaded {
                let path = PathBuf::from(item.path);
                if !valid_program(&path) || !is_valid_sha256_hex(&item.sha256) {
                    continue;
                }
                let entry = ApprovedProgramEntry {
                    path,
                    sha256: item.sha256.to_ascii_lowercase(),
                };
                if list.len() < 64
                    && !list.iter().any(|e| {
                        e.path
                            .as_os_str()
                            .eq_ignore_ascii_case(entry.path.as_os_str())
                    })
                {
                    list.push(entry);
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
        if !valid_program(&path) {
            return Err(AppError::InvalidRequest(
                "Geçerli bir yerel Windows uygulaması (.exe) seçin (geçici dizinler ve göreli yollar engellenir)"
                    .into(),
            ));
        }
        let sha256 = hash_executable(&path)?;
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
            .position(|p| p.path.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
        {
            Some(i) => {
                // Explicit user re-selection reapproves an updated executable hash.
                list[i].sha256 = sha256;
                i
            }
            None if list.len() >= 64 => {
                return Err(AppError::InvalidRequest(
                    "En fazla 64 uygulama kaydedilebilir".into(),
                ));
            }
            None => {
                list.push(ApprovedProgramEntry { path, sha256 });
                list.len() - 1
            }
        };
        let saved: Vec<ApprovedProgram> = list
            .iter()
            .map(|p| ApprovedProgram {
                path: p.path.to_string_lossy().into_owned(),
                sha256: p.sha256.clone(),
            })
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

fn is_unsafe_system_chord(held: &[u16]) -> bool {
    const VK_SHIFT: u16 = 0x10;
    const VK_CONTROL: u16 = 0x11;
    const VK_MENU: u16 = 0x12;
    const VK_ESCAPE: u16 = 0x1B;
    const VK_DELETE: u16 = 0x2E;
    const VK_L: u16 = 0x4C;
    const VK_R: u16 = 0x52;
    const VK_X: u16 = 0x58;
    const VK_LWIN: u16 = 0x5B;

    let has = |k: u16| held.contains(&k);
    // Block high-risk OS shell/security chords while preserving standard user shortcuts.
    (has(VK_LWIN) && (has(VK_R) || has(VK_X) || has(VK_L)))
        || (has(VK_CONTROL) && has(VK_SHIFT) && has(VK_ESCAPE))
        || (has(VK_CONTROL) && has(VK_MENU) && has(VK_DELETE))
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
                if is_unsafe_system_chord(&held) {
                    return Err(AppError::InvalidRequest(
                        "Güvenlik nedeniyle bu sistem kısayolu (Win+R, Win+X, Win+L, Ctrl+Shift+Esc, Ctrl+Alt+Del) makrolarda engellenmiştir"
                            .into(),
                    ));
                }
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
    if target == 0 {
        return false;
    }
    let mut held = Vec::new();
    let success = events.iter().all(|ev| {
        if stop.load(Ordering::Acquire) || target != focus() {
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
                if down && (stop.load(Ordering::Acquire) || target != focus()) {
                    return false;
                }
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
                let entry = self
                    .0
                    .lock()
                    .ok()
                    .and_then(|v| v.get(*program).cloned())
                    .ok_or_else(|| {
                        AppError::InvalidRequest(
                            "Uygulama bulunamadı. Atama için uygulamayı yeniden seçin".into(),
                        )
                    })?;
                if !verify_approved_entry(&entry) {
                    return Err(AppError::InvalidRequest(
                        "Uygulama dosyası değişti veya doğrulanamadı. Çalıştırmadan önce uygulamayı yeniden seçip onaylayın"
                            .into(),
                    ));
                }
                Ok(Arc::new(move |stop| {
                    !stop.load(Ordering::Acquire)
                        && verify_approved_entry(&entry)
                        && std::process::Command::new(&entry.path).spawn().is_ok()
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
    #[test]
    fn unsafe_system_chords_blocked_and_legitimate_shortcuts_allowed() {
        // Win+R (227 + 21), Win+X (227 + 27), Win+L (227 + 15)
        for key in [21u8, 27, 15] {
            let blocked = [
                KeyDown { hid_usage: 227 },
                KeyDown { hid_usage: key },
                KeyUp { hid_usage: key },
                KeyUp { hid_usage: 227 },
            ];
            assert!(compile(&blocked, 1).is_err(), "Win+{key} must be blocked");
        }
        // Ctrl+Shift+Esc (224 + 225 + 41)
        let taskmgr = [
            KeyDown { hid_usage: 224 },
            KeyDown { hid_usage: 225 },
            KeyDown { hid_usage: 41 },
            KeyUp { hid_usage: 41 },
            KeyUp { hid_usage: 225 },
            KeyUp { hid_usage: 224 },
        ];
        assert!(compile(&taskmgr, 1).is_err());
        // Ctrl+Alt+Del (224 + 226 + 76)
        let sas = [
            KeyDown { hid_usage: 224 },
            KeyDown { hid_usage: 226 },
            KeyDown { hid_usage: 76 },
            KeyUp { hid_usage: 76 },
            KeyUp { hid_usage: 226 },
            KeyUp { hid_usage: 224 },
        ];
        assert!(compile(&sas, 1).is_err());
        // Legitimate shortcuts: Win+Shift+S (227 + 225 + 22) and Alt+Tab (226 + 43)
        let snip = [
            KeyDown { hid_usage: 227 },
            KeyDown { hid_usage: 225 },
            KeyDown { hid_usage: 22 },
            KeyUp { hid_usage: 22 },
            KeyUp { hid_usage: 225 },
            KeyUp { hid_usage: 227 },
        ];
        assert!(compile(&snip, 1).is_ok());
        let alt_tab = [
            KeyDown { hid_usage: 226 },
            KeyDown { hid_usage: 43 },
            KeyUp { hid_usage: 43 },
            KeyUp { hid_usage: 226 },
        ];
        assert!(compile(&alt_tab, 1).is_ok());
    }
    #[test]
    fn executable_path_validation_rejects_traversal_unc_and_temp() {
        assert!(valid_program(Path::new(r"C:\Program Files\App\app.exe")));
        assert!(!valid_program(Path::new(r"C:\Program Files\..\evil.exe")));
        assert!(!valid_program(Path::new(r"C:relative.exe")));
        assert!(!valid_program(Path::new(r"\\server\share\app.exe")));
        assert!(!valid_program(Path::new(
            r"C:\Users\synthetic_test_user\AppData\Local\Temp\dropper.exe"
        )));
        assert!(!valid_program(Path::new(r"C:\Windows\Temp\dropper.exe")));
        assert!(!valid_program(Path::new(r"C:\Program Files\App\app.bat")));
    }
}
