//! Scoped owner of one temporary special-key assignment. The worker never
//! opens a keyboard input collection, records input or replays a saved mapping.
use crate::{AppError, AppResult, SystemCoreApp};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use system_core::HidTransport;
use system_devices::{HidppClient, HidppDeviceState};

type Handler = Arc<dyn Fn() -> bool + Send + Sync>;

struct Worker {
    stop: Arc<AtomicBool>,
    task: JoinHandle<system_core::Result<()>>,
}
impl Worker {
    fn finish(self) -> AppResult<()> {
        self.stop.store(true, Ordering::Release);
        self.task.join().ok().and_then(Result::ok).ok_or_else(||AppError::Platform("Kısayol doğrulanmış geri yükleme olmadan durdu. Klavyeyi yeniden bağlayıp Analiz çalıştırın. Hiçbir ayar yeniden uygulanmadı.".into()))
    }
}
#[derive(Default)]
pub(crate) struct ShortcutRunner {
    handler: Mutex<Option<Handler>>,
    pub(crate) programs: crate::software::Programs,
    worker: Mutex<Option<Worker>>,
}
impl ShortcutRunner {
    pub(crate) fn start(
        &self,
        mut client: HidppClient,
        mut hid: Box<dyn HidTransport>,
        state: HidppDeviceState,
        cid: u16,
        action: &system_core::adapter::SoftwareAction,
    ) -> AppResult<()> {
        let handler = self
            .handler
            .lock()
            .ok()
            .and_then(|h| h.clone())
            .ok_or_else(|| {
                AppError::InvalidRequest("Masaüstü kısayol işleyicisi kayıtlı değil".into())
            })?;
        let play = self.programs.prepare(action, handler)?;
        let mut active = self
            .worker
            .lock()
            .map_err(|_| AppError::Platform("Kısayol servisi kullanılamıyor".into()))?;
        if active.is_some() {
            return Err(AppError::InvalidRequest(
                "Önce etkin kısayolu serbest bırakın".into(),
            ));
        }
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let signal = stop.clone();
        let task = thread::Builder::new()
            .name("special-key".into())
            .spawn(move || {
                let (press, queue) = mpsc::sync_channel::<()>(1);
                let cancel = signal.clone();
                let worker = thread::Builder::new()
                    .name("shortcut-action".into())
                    .spawn(move || {
                        while queue.recv().is_ok() {
                            if cancel.load(Ordering::Acquire) {
                                break;
                            }
                            if !play(&cancel) {
                                cancel.store(true, Ordering::Release);
                                break;
                            }
                        }
                    })
                    .map_err(|_| {
                        system_core::SystemCoreError::ProtocolError(
                            "Action handler unavailable".into(),
                        )
                    })?;
                let result = client.run_shortcut(hid.as_mut(), &state, cid, &signal, tx, &|| {
                    !matches!(press.try_send(()), Err(mpsc::TrySendError::Disconnected(_)))
                });
                signal.store(true, Ordering::Release);
                drop(press);
                let _ = worker.join();
                result
            })
            .map_err(|_| AppError::Platform("Kısayol işleyicisi başlatılamadı".into()))?;
        let worker = Worker { stop, task };
        if rx.recv_timeout(Duration::from_secs(9)).is_err() {
            worker.finish()?;
            return Err(AppError::Timeout(
                "Kısayol etkinleştirme zaman aşımına uğradı".into(),
            ));
        }
        *active = Some(worker);
        Ok(())
    }
    pub(crate) fn stop(&self) -> AppResult<()> {
        let mut worker = self
            .worker
            .lock()
            .map_err(|_| AppError::Platform("Kısayol servisi kullanılamıyor".into()))?;
        if let Some(w) = worker.take() {
            w.finish()?
        }
        Ok(())
    }
    fn ended(&self) -> bool {
        self.worker
            .lock()
            .is_ok_and(|w| w.as_ref().is_some_and(|w| w.task.is_finished()))
    }
}
impl Drop for ShortcutRunner {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
impl SystemCoreApp {
    pub fn register_shortcut_handler(&self, handler: impl Fn() -> bool + Send + Sync + 'static) {
        if let Ok(mut slot) = self.shortcut.handler.lock() {
            *slot = Some(Arc::new(handler))
        }
    }
    pub(crate) fn stop_shortcut(&self) -> AppResult<()> {
        let result = self.shortcut.stop();
        if result.is_err() {
            self.invalidate_hidpp(false)
        }
        result
    }
    /// Called by the desktop watcher on resume or after a worker disconnect.
    pub fn check_shortcut_session(&self, resumed: bool) {
        if !resumed && !self.shortcut.ended() {
            return;
        }
        self.invalidate_hidpp(self.shortcut.stop().is_ok());
    }
    fn invalidate_hidpp(&self, restored: bool) {
        if let Ok(mut guard) = self.state.lock() {
            let generation = guard.policy.generation();
            if !guard
                .active_session
                .as_ref()
                .is_some_and(|s| s.hidpp_snapshot.is_some())
            {
                return;
            }

            let _ = guard.policy.set_read_only_mode(true, generation);
            if let Some(s) = guard.active_session.as_mut() {
                s.clear_providers();
                if !restored {
                    s.hidpp_status = Some("restore_unconfirmed".into());
                }
                s.read_only_mode = true;
                s.write_unlocked = false;
                s.analysis.explanations.push(if restored{"HID++ oturumu sona erdi. Güncel ayarları okumak için klavyeyi uyandırıp yeniden bağlanın."}else{"HID++ bağlantısı kesildi. Kısayol geri yüklemesi doğrulanamadı. Devam etmeden önce yeniden bağlanıp Analiz çalıştırın."}.into());
            }
            guard.revision += 1;
        }
    }
}
