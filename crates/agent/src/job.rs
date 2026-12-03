//! Kill-on-close job object: when the agent dies, every renderer it spawned dies
//! with it (design §5.1).

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};

pub struct KillJob {
    handle: HANDLE,
}

// SAFETY: the handle is uniquely owned by this struct and only closed on drop.
unsafe impl Send for KillJob {}

impl Drop for KillJob {
    fn drop(&mut self) {
        // SAFETY: `handle` was created by CreateJobObjectW and is closed once.
        unsafe { let _ = CloseHandle(self.handle); };
    }
}

pub fn create_kill_job() -> windows::core::Result<KillJob> {
    // SAFETY: no attributes or name are needed; the handle is owned by KillJob.
    unsafe {
        let handle = CreateJobObjectW(None, None)?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if let Err(error) = SetInformationJobObject(
            handle,
            JobObjectExtendedLimitInformation,
            &limits as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        ) {
            let _ = CloseHandle(handle);
            return Err(error);
        }
        Ok(KillJob { handle })
    }
}

pub fn assign(job: &KillJob, process: HANDLE) -> windows::core::Result<()> {
    // SAFETY: both handles are valid for the duration of the call.
    unsafe { AssignProcessToJobObject(job.handle, process) }
}

