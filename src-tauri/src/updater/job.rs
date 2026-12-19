//! A builder ends with Mango, however Mango ends: killed or crashed, it left a compiler at work for an hour, and a
//! second preparation could start over the first in the same folder (P-20). Windows ends the programs of a job as its
//! last handle closes, and Mango's goes with it.

use std::ffi::c_void;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE};

/// The programs of a builder: closed, it ends those still there.
pub(super) struct Job(HANDLE);

// SAFETY: a handle Windows lets any thread use
unsafe impl Send for Job {}
// SAFETY: the same
unsafe impl Sync for Job {}

impl Job {
    /// The program `pid`, with all it starts from now on.
    pub(super) fn of(pid: u32) -> Option<Self> {
        // SAFETY: handles closed here or by `drop`, and a structure given with its size
        unsafe {
            let job = Job(CreateJobObjectW(std::ptr::null(), std::ptr::null()));
            if job.0.is_null() || !job.ends_what_is_left(true) {
                return None;
            }
            let process = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
            if process.is_null() {
                return None;
            }
            let held = AssignProcessToJobObject(job.0, process) != 0;
            CloseHandle(process);
            held.then_some(job)
        }
    }

    /// Whether what still runs ends with the job.
    fn ends_what_is_left(&self, ends: bool) -> bool {
        // SAFETY: a structure of numbers, given with its size
        unsafe {
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = if ends { JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE } else { 0 };
            let size = size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
            SetInformationJobObject(self.0, JobObjectExtendedLimitInformation, &limits as *const _ as *const c_void, size) != 0
        }
    }

    /// Its builder went through: what it leaves running, a compiler's server, goes on.
    pub(super) fn let_go(self) {
        self.ends_what_is_left(false);
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: this one's own handle, closed once
            unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;

    #[test]
    fn a_builder_s_programs_end_with_its_job() {
        let start = || {
            std::process::Command::new("cmd.exe").args(["/C", "ping -n 20 127.0.0.1 >NUL"]).creation_flags(0x08000000).spawn().unwrap()
        };
        let mut builder = start();
        let job = Job::of(builder.id()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(builder.try_wait().unwrap().is_none());
        drop(job);
        let started = std::time::Instant::now();
        assert!(!builder.wait().unwrap().success() || started.elapsed().as_secs() < 5);
        assert!(started.elapsed().as_secs() < 5, "ended with it");

        let mut server = start();
        Job::of(server.id()).unwrap().let_go();
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(server.try_wait().unwrap().is_none(), "left running");
        for pid in crate::close::with_children(server.id()) {
            crate::close::end_now(pid);
        }
        let _ = server.wait();
    }
}
