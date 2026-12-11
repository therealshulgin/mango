//! One Mango at a time on a data folder. Each one keeps the settings and the library in memory and
//! saves them whole: with two open, the last one to save undid what the other had saved, play time
//! and installs included.

use std::path::Path;

/// The Mango open on a data folder. Another one started on it calls it to the front and leaves.
pub struct Instance {
    /// A Windows event both know by its name, open until the process ends. 0 when Windows refused
    /// it: each one opens then.
    #[cfg(windows)]
    event: isize,
}

#[cfg(windows)]
impl Instance {
    /// `None` when a Mango is already open on this data folder.
    pub fn claim(data_dir: &Path) -> Option<Self> {
        use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
        use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent};
        use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

        // One name per folder, whatever path leads to it, and no backslash in it
        let dir = std::fs::canonicalize(data_dir).unwrap_or_else(|_| data_dir.to_path_buf());
        let name = format!("Local\\Mango {}", dir.to_string_lossy().replace('\\', "/"));
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: a zero-terminated string that outlives the call; the attributes may be null
        let (event, error) =
            unsafe { (CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()), GetLastError()) };
        if !event.is_null() && error == ERROR_ALREADY_EXISTS {
            // SAFETY: the event just opened. The player started this Mango: it may come to the
            // front, and lets the other one do so
            unsafe {
                AllowSetForegroundWindow(ASFW_ANY);
                SetEvent(event);
            }
            return None;
        }
        Some(Instance { event: event as isize })
    }

    /// Runs `show` each time another Mango is started on this data folder.
    pub fn on_call(self, show: impl Fn() + Send + 'static) {
        use windows_sys::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
        use windows_sys::Win32::System::Threading::{WaitForSingleObject, INFINITE};

        if self.event == 0 {
            return;
        }
        std::thread::spawn(move || {
            // SAFETY: an event that stays open until the process ends
            while unsafe { WaitForSingleObject(self.event as HANDLE, INFINITE) } == WAIT_OBJECT_0 {
                show();
            }
        });
    }
}

#[cfg(not(windows))]
impl Instance {
    pub fn claim(_data_dir: &Path) -> Option<Self> {
        Some(Instance {})
    }

    pub fn on_call(self, _show: impl Fn() + Send + 'static) {}
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    #[test]
    fn a_second_mango_on_the_same_data_calls_the_first_one() {
        let root = std::env::temp_dir().join(format!("mango-instance-{}", uuid::Uuid::new_v4()));
        let (data, portable) = (root.join("data"), root.join("portable"));
        for dir in [&data, &portable] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let first = Instance::claim(&data).expect("the first one opens");
        // Heard once the first one is ready, when it is still starting
        assert!(Instance::claim(&data).is_none());
        let (call, calls) = channel();
        first.on_call(move || call.send(()).unwrap());
        assert!(calls.recv_timeout(Duration::from_secs(5)).is_ok());
        // The same folder under another path
        assert!(Instance::claim(&portable.join("..").join("DATA")).is_none());
        assert!(calls.recv_timeout(Duration::from_secs(5)).is_ok());

        // A portable copy, with its own data, opens beside it
        assert!(Instance::claim(&portable).is_some());
        assert!(calls.recv_timeout(Duration::from_millis(200)).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
