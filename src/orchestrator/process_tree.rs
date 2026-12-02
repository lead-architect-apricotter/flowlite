//! Starting a command so that everything it starts can be ended with it.
//!
//! `sh -c` execs only for a single command; for anything with a `;`, a pipe or a background
//! job it forks, so signalling the process flowlite spawned leaves the real work running.
//! A command is therefore started inside a unit the operating system can end as a whole, and
//! this module is the one place that knows what the unit is:
//!
//! - Unix: a process group, the spawned process being its leader. Asked to stop with
//!   SIGTERM, ended with SIGKILL, and gone when `killpg(group, 0)` reports ESRCH.
//! - Windows: a job object, the command being put in it before it has run a single
//!   instruction. Asked to stop with Ctrl-Break, ended with `TerminateJobObject`, and gone
//!   when the job has no active processes.

use std::io;

use tokio::process::{Child, Command};

#[cfg(unix)]
use self::unix as imp;
#[cfg(windows)]
use self::windows as imp;

/// The unit a command runs in: everything of the command that can still be running.
pub struct ProcessTree(imp::Tree);

impl ProcessTree {

    /// Spawns `command` as the root of a new tree. The command's own settings (arguments,
    /// environment, pipes) are left as the caller set them.
    pub fn spawn(command: &mut Command) -> io::Result<(Child, ProcessTree)> {
        let (child, tree) = imp::spawn(command)?;

        Ok((child, ProcessTree(tree)))
    }

    /// The number recorded as the attempt's `process_group_id`: the pid of the process
    /// flowlite spawned, which on Unix is also the group's id.
    pub fn id(&self) -> i32 {
        self.0.id()
    }

    /// Asks the tree to exit, which most tools do cleanly: an agent finishes its write,
    /// git releases its lock. Ending it is `kill`, after the grace.
    ///
    /// On Windows this is Ctrl-Break to the command's process group, which only reaches
    /// processes that share flowlite's console. With no console (flowlite run as a service,
    /// say) nothing is sent and the command is ended by `kill` when the grace runs out.
    pub fn terminate(&self) {
        self.0.terminate();
    }

    /// Ends every process of the tree, with no chance to clean up. Ending a tree that is
    /// already gone is not an error: it is the state that was wanted.
    pub fn kill(&self) {
        self.0.kill();
    }

    /// Whether nothing of the tree is left. The tree can outlive the process that was
    /// spawned: a grandchild cleaning up after `terminate` is still in it.
    pub fn is_gone(&self) -> bool {
        self.0.is_gone()
    }
}


#[cfg(unix)]
mod unix {
    use std::io;

    use tokio::process::{Child, Command};

    /// The group id, which is the pid of the process that was spawned.
    pub struct Tree(i32);

    pub fn spawn(command: &mut Command) -> io::Result<(Child, Tree)> {

        // Its own process group, so a timeout or a stop can signal the command's whole
        // process tree rather than only the shell that flowlite spawned. The group id is
        // this child's pid.
        command.process_group(0);

        let child = command.spawn()?;

        // `id` answers None only once the child has been reaped, which cannot have happened
        // yet; the error is for the day that stops being true.
        let id = child
            .id()
            .ok_or_else(|| io::Error::other("the spawned command has no process id"))?;

        Ok((child, Tree(id as i32)))
    }

    impl Tree {

        pub fn id(&self) -> i32 {
            self.0
        }

        pub fn terminate(&self) {
            self.signal(libc::SIGTERM);
        }

        pub fn kill(&self) {
            self.signal(libc::SIGKILL);
        }

        pub fn is_gone(&self) -> bool {

            // Signal 0 delivers nothing and only asks whether any process is there to
            // receive. Safe for the same reason as `signal`.
            let probe = unsafe { libc::killpg(self.0, 0) };

            probe == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
        }

        fn signal(&self, signal: libc::c_int) {
            // Safe: killpg only delivers a signal, and a group that is already gone
            // reports ESRCH, which is exactly the state we wanted.
            unsafe { libc::killpg(self.0, signal) };
        }
    }
}


#[cfg(windows)]
mod windows {
    use std::io;

    use tokio::process::{Child, Command};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation,
        QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        CREATE_NEW_PROCESS_GROUP, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
    };

    /// A job object and the pid of the command that was put in it. The job is closed with the
    /// tree, which ends anything still in it (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`): a
    /// flowlite that exits or crashes takes its commands with it, since a stored pid cannot
    /// be trusted to find them again.
    pub struct Tree {
        job: Handle,
        pid: u32,
    }

    struct Handle(HANDLE);

    // Safe: a job handle is a kernel object reference, usable from any thread.
    unsafe impl Send for Handle {}
    unsafe impl Sync for Handle {}

    impl Drop for Handle {
        fn drop(&mut self) {
            // Safe: the handle is owned by this value and closed only here.
            unsafe { CloseHandle(self.0) };
        }
    }

    pub fn spawn(command: &mut Command) -> io::Result<(Child, Tree)> {

        // Suspended, so the command cannot start a process of its own before it is in the
        // job: a process started earlier would not be part of it. A new process group is
        // what makes Ctrl-Break reachable to the command alone.
        command.creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_SUSPENDED);

        let mut child = command.spawn()?;

        match put_in_a_job_and_resume(&child) {
            Ok(tree) => Ok((child, tree)),
            Err(error) => {
                // Nothing of it has run. Ended here rather than left suspended for ever.
                let _ = child.start_kill();
                Err(error)
            }
        }
    }

    fn put_in_a_job_and_resume(child: &Child) -> io::Result<Tree> {

        let pid = child
            .id()
            .ok_or_else(|| io::Error::other("the spawned command has no process id"))?;

        let process = child
            .raw_handle()
            .ok_or_else(|| io::Error::other("the spawned command has no process handle"))?;

        // Safe: no security attributes and no name are passed, and the result is checked.
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };

        if job.is_null() {
            return Err(io::Error::last_os_error());
        }

        let job = Handle(job);

        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

        // Safe: `limits` is a live value of the structure the information class names, and
        // the size passed is its size.
        let set = unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };

        if set == 0 {
            return Err(io::Error::last_os_error());
        }

        // Safe: both handles are live; the process handle is borrowed from `child`.
        if unsafe { AssignProcessToJobObject(job.0, process as HANDLE) } == 0 {
            return Err(io::Error::last_os_error());
        }

        resume_threads(pid)?;

        Ok(Tree { job, pid })
    }

    /// Resumes the threads of a process created suspended, which is its first thread alone.
    /// std keeps `CreateProcess`'s thread handle to itself, so the thread is found by
    /// walking the system's threads for the process's id.
    fn resume_threads(pid: u32) -> io::Result<()> {

        // Safe: a snapshot of every thread; the handle is closed below.
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };

        if snapshot == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }

        let snapshot = Handle(snapshot);

        let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
        entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;

        let mut resumed = false;

        // Safe: `entry` is a live THREADENTRY32 with its size set, as both calls require.
        let mut more = unsafe { Thread32First(snapshot.0, &mut entry) } != 0;

        while more {
            if entry.th32OwnerProcessID == pid {
                // Safe: the thread id came from the snapshot; the handle is closed below.
                let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };

                if thread.is_null() {
                    return Err(io::Error::last_os_error());
                }

                let thread = Handle(thread);

                // Safe: the handle is live and was opened with the right to resume it.
                if unsafe { ResumeThread(thread.0) } == u32::MAX {
                    return Err(io::Error::last_os_error());
                }

                resumed = true;
            }

            // Safe: as for Thread32First.
            more = unsafe { Thread32Next(snapshot.0, &mut entry) } != 0;
        }

        if resumed {
            Ok(())
        } else {
            Err(io::Error::other("the suspended command has no thread to resume"))
        }
    }

    impl Tree {

        pub fn id(&self) -> i32 {
            self.pid as i32
        }

        pub fn terminate(&self) {
            // Safe: a failure (no shared console, a group already gone) is the answer "not
            // sent", which the grace and `kill` that follow are there to cover.
            unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, self.pid) };
        }

        pub fn kill(&self) {
            // Safe: the job handle is live; ending a job with no processes is a no-op.
            unsafe { TerminateJobObject(self.job.0, 1) };
        }

        pub fn is_gone(&self) -> bool {

            let mut accounting: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { std::mem::zeroed() };

            // Safe: `accounting` is a live value of the structure the information class
            // names, and the size passed is its size.
            let queried = unsafe {
                QueryInformationJobObject(
                    self.job.0,
                    JobObjectBasicAccountingInformation,
                    (&mut accounting as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                    std::mem::size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                    std::ptr::null_mut(),
                )
            };

            // A job that cannot be asked about is not reported gone, so a kill still follows.
            queried != 0 && accounting.ActiveProcesses == 0
        }
    }
}
