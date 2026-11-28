//! Child processes held in a Windows job: ending the job ends every process in it, the child's
//! own children too, and closing it ends them when this process dies. Elsewhere only the child
//! itself is ended.

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::io;
    use std::mem::{size_of, zeroed};
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command};
    use std::ptr;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
        JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    /// Closing it kills the child, if it still runs.
    pub struct Job(HANDLE);

    impl Job {
        /// Ends every process in the job, so none holds the child's pipes open.
        pub fn terminate(&self) {
            // SAFETY: the handle is a live job handle owned by `self`.
            unsafe { TerminateJobObject(self.0, 1) };
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle came from CreateJobObjectW and is closed only here.
            unsafe { CloseHandle(self.0) };
        }
    }

    /// A crash ends the child at once instead of waiting on the error-reporting dialog, and the
    /// child may start no process of its own.
    pub fn limit_memory(child: &Child, limit_bytes: usize) -> io::Result<Job> {
        assign(
            child,
            JOB_OBJECT_LIMIT_PROCESS_MEMORY
                | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
                | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
                | JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
            limit_bytes,
        )
    }

    /// No limit but one: the child and whatever it starts die with the job.
    pub fn contain(child: &Child) -> io::Result<Job> {
        assign(child, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, 0)
    }

    fn assign(child: &Child, flags: u32, memory_limit_bytes: usize) -> io::Result<Job> {
        // SAFETY: plain Win32 calls on a job this function owns and the child's live handle;
        // the limit structure outlives the call that reads it.
        unsafe {
            let handle = CreateJobObjectW(ptr::null(), ptr::null());
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = Job(handle);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
            limits.BasicLimitInformation.LimitFlags = flags;
            limits.BasicLimitInformation.ActiveProcessLimit = 1;
            limits.ProcessMemoryLimit = memory_limit_bytes;
            let set = SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast::<c_void>(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if set == 0 || AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(job)
        }
    }

    pub fn hide_window(command: &mut Command) {
        command.creation_flags(CREATE_NO_WINDOW);
    }
}

#[cfg(not(windows))]
mod imp {
    use std::io;
    use std::process::{Child, Command};

    pub struct Job;

    impl Job {
        pub fn terminate(&self) {}
    }

    pub fn limit_memory(_child: &Child, _limit_bytes: usize) -> io::Result<Job> {
        Ok(Job)
    }

    pub fn contain(_child: &Child) -> io::Result<Job> {
        Ok(Job)
    }

    pub fn hide_window(_command: &mut Command) {}
}

pub(crate) use imp::{contain, hide_window, limit_memory};
