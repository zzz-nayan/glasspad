use std::thread::{self, JoinHandle};
use tauri::{AppHandle, Manager};

/// Brings the main Glasspad window out of the tray or minimized state and focuses it.
pub fn activate_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;
    use std::time::Duration;
    use winapi::shared::winerror::ERROR_ALREADY_EXISTS;
    use winapi::um::errhandlingapi::GetLastError;
    use winapi::um::handleapi::CloseHandle;
    use winapi::um::synchapi::{
        CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForMultipleObjects,
    };
    use winapi::um::winbase::{INFINITE, WAIT_OBJECT_0};
    use winapi::um::winnt::{EVENT_MODIFY_STATE, HANDLE};
    use winapi::um::winuser::{
        AllowSetForegroundWindow, FindWindowW, SetForegroundWindow, ShowWindow, ASFW_ANY,
        SW_RESTORE,
    };

    const DEFAULT_MUTEX_NAME: &str = "Local\\GlasspadDesktopSingleInstance";
    const DEFAULT_EVENT_NAME: &str = "Local\\GlasspadDesktopActivateEvent";

    #[derive(Debug)]
    struct SendHandle(HANDLE);

    unsafe impl Send for SendHandle {}

    impl Drop for SendHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    pub fn set_app_user_model_id(app_id: &str) {
        #[link(name = "shell32")]
        extern "system" {
            fn SetCurrentProcessExplicitAppUserModelID(app_id: *const u16) -> i32;
        }
        let wide = to_wide(app_id);
        unsafe {
            let _ = SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
        }
    }

    pub enum SingleInstanceOutcome {
        Primary(SingleInstanceGuard),
        AlreadyRunning,
    }

    pub struct SingleInstanceGuard {
        _mutex: Option<SendHandle>,
        activate_event: Option<SendHandle>,
        stop_event: Option<SendHandle>,
        listener: Option<JoinHandle<()>>,
    }

    impl SingleInstanceGuard {
        pub fn acquire_default() -> SingleInstanceOutcome {
            acquire_named(DEFAULT_MUTEX_NAME, DEFAULT_EVENT_NAME)
        }

        pub fn start_activation_listener<F>(&mut self, mut on_activate: F)
        where
            F: FnMut() + Send + 'static,
        {
            let Some(act) = self.activate_event.as_ref().map(|h| h.0) else {
                return;
            };
            let Some(stop) = self.stop_event.as_ref().map(|h| h.0) else {
                return;
            };
            let act_raw = act as usize;
            let stop_raw = stop as usize;
            self.listener = Some(thread::spawn(move || {
                let handles = [act_raw as HANDLE, stop_raw as HANDLE];
                loop {
                    let rc = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
                    if rc == WAIT_OBJECT_0 {
                        on_activate();
                    } else {
                        break;
                    }
                }
            }));
        }

        pub fn shutdown(&mut self) {
            if let Some(stop) = self.stop_event.as_ref() {
                unsafe {
                    SetEvent(stop.0);
                }
            }
            if let Some(handle) = self.listener.take() {
                let _ = handle.join();
            }
            self.activate_event.take();
            self.stop_event.take();
            self._mutex.take();
        }
    }

    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            self.shutdown();
        }
    }

    pub fn acquire_named(mutex_name: &str, event_name: &str) -> SingleInstanceOutcome {
        let mutex_wide = to_wide(mutex_name);
        let event_wide = to_wide(event_name);

        let mutex = unsafe { CreateMutexW(ptr::null_mut(), 1, mutex_wide.as_ptr()) };
        if mutex.is_null() {
            return SingleInstanceOutcome::Primary(SingleInstanceGuard {
                _mutex: None,
                activate_event: None,
                stop_event: None,
                listener: None,
            });
        }

        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            unsafe {
                CloseHandle(mutex);
                AllowSetForegroundWindow(ASFW_ANY);
            }

            let mut signaled = false;
            for _ in 0..20 {
                let ev = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, event_wide.as_ptr()) };
                if !ev.is_null() {
                    unsafe {
                        SetEvent(ev);
                        CloseHandle(ev);
                    }
                    signaled = true;
                    break;
                }
                thread::sleep(Duration::from_millis(25));
            }

            if !signaled {
                let title = to_wide("Glasspad");
                let hwnd = unsafe { FindWindowW(ptr::null(), title.as_ptr()) };
                if !hwnd.is_null() {
                    unsafe {
                        ShowWindow(hwnd, SW_RESTORE);
                        SetForegroundWindow(hwnd);
                    }
                }
            }

            return SingleInstanceOutcome::AlreadyRunning;
        }

        let activate_ev = unsafe { CreateEventW(ptr::null_mut(), 0, 0, event_wide.as_ptr()) };
        let stop_ev = unsafe { CreateEventW(ptr::null_mut(), 1, 0, ptr::null()) };

        SingleInstanceOutcome::Primary(SingleInstanceGuard {
            _mutex: Some(SendHandle(mutex)),
            activate_event: (!activate_ev.is_null()).then_some(SendHandle(activate_ev)),
            stop_event: (!stop_ev.is_null()).then_some(SendHandle(stop_ev)),
            listener: None,
        })
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn set_app_user_model_id(_app_id: &str) {}

    pub enum SingleInstanceOutcome {
        Primary(SingleInstanceGuard),
        #[allow(dead_code)]
        AlreadyRunning,
    }

    pub struct SingleInstanceGuard;

    impl SingleInstanceGuard {
        pub fn acquire_default() -> SingleInstanceOutcome {
            SingleInstanceOutcome::Primary(Self)
        }

        pub fn start_activation_listener<F>(&mut self, _on_activate: F)
        where
            F: FnMut() + Send + 'static,
        {
        }

        pub fn shutdown(&mut self) {}
    }
}

pub use imp::{set_app_user_model_id, SingleInstanceGuard, SingleInstanceOutcome};

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    #[test]
    fn duplicate_instance_signals_existing_and_returns_already_running() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let mutex_name = format!("Local\\GlasspadTestMutex_{}_{}", std::process::id(), nanos);
        let event_name = format!("Local\\GlasspadTestEvent_{}_{}", std::process::id(), nanos);

        let SingleInstanceOutcome::Primary(mut primary) =
            imp::acquire_named(&mutex_name, &event_name)
        else {
            panic!("first acquire must be Primary");
        };

        let hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = Arc::clone(&hits);
        primary.start_activation_listener(move || {
            hits_clone.fetch_add(1, Ordering::SeqCst);
        });

        assert!(matches!(
            imp::acquire_named(&mutex_name, &event_name),
            SingleInstanceOutcome::AlreadyRunning
        ));

        for _ in 0..20 {
            if hits.load(Ordering::SeqCst) > 0 {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        primary.shutdown();

        // After primary shuts down, a fresh instance acquires Primary cleanly.
        let SingleInstanceOutcome::Primary(mut next) =
            imp::acquire_named(&mutex_name, &event_name)
        else {
            panic!("acquire after shutdown must be Primary");
        };
        next.shutdown();
    }
}
