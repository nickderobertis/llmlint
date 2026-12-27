//! A program and everything it starts, ended together: a process group on Unix, a
//! job on Windows. A process that leaves its group or job on purpose is beyond both.

use std::io;
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};

pub use self::system::end_running;
pub(crate) use self::system::end_with_this_process;
use self::system::Whole;

/// A running program and everything it started, ended when this is dropped.
pub struct ProgramTree {
    first: Child,
    whole: Whole,
}

impl ProgramTree {
    /// Start `command`, apart from whatever ends its caller.
    pub fn start(command: &mut Command) -> io::Result<ProgramTree> {
        let (first, whole) = Whole::start(command)?;
        Ok(ProgramTree { first, whole })
    }

    /// The first process's id.
    pub fn id(&self) -> u32 {
        self.first.id()
    }

    /// The first process's standard input and output, once.
    pub fn pipes(&mut self) -> (Option<ChildStdin>, Option<ChildStdout>) {
        (self.first.stdin.take(), self.first.stdout.take())
    }

    /// The first process's standard error, once.
    pub fn errors(&mut self) -> Option<ChildStderr> {
        self.first.stderr.take()
    }

    /// Whether the first process has ended; others may still run.
    pub fn first_has_ended(&mut self) -> bool {
        self.whole.first_has_ended(&mut self.first)
    }

    /// End all of it, and say whether the first process had succeeded.
    pub fn end(mut self) -> bool {
        self.whole.end();
        self.first.wait().is_ok_and(|status| status.success())
    }
}

impl Drop for ProgramTree {
    fn drop(&mut self) {
        self.whole.end();
        // Reaps it; one already waited for gives its status again.
        let _ = self.first.wait();
    }
}

#[cfg(unix)]
mod system {
    use std::io;
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, MutexGuard, Once, PoisonError};
    use std::thread;

    use rustix::process::{kill_process_group, waitid, Pid, Signal, WaitId, WaitIdOptions};
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    use signal_hook::iterator::Signals;
    use signal_hook::low_level::emulate_default_handler;

    /// Every group running now, and whether any more may start.
    static RUNNING: Mutex<Vec<Pid>> = Mutex::new(Vec::new());
    static ENDING: AtomicBool = AtomicBool::new(false);

    fn running() -> MutexGuard<'static, Vec<Pid>> {
        RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub struct Whole {
        group: Option<Pid>,
    }

    impl Whole {
        pub fn start(command: &mut Command) -> io::Result<(Child, Whole)> {
            // Held while it starts, so that no signal falls between the two.
            let mut running = running();
            if ENDING.load(Ordering::Relaxed) {
                return Err(io::Error::other("this process is ending"));
            }
            let first = command.process_group(0).spawn()?;
            let group = Pid::from_child(&first);
            running.push(group);
            Ok((first, Whole { group: Some(group) }))
        }

        /// It is not reaped here, which keeps its number, and so its group's, from
        /// being given to another process before the group is ended.
        pub fn first_has_ended(&self, _: &mut Child) -> bool {
            let Some(group) = self.group else {
                return true;
            };
            let look = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
            match waitid(WaitId::Pid(group), look) {
                Ok(found) => found.is_some(),
                Err(e) => e != rustix::io::Errno::INTR,
            }
        }

        pub fn end(&mut self) {
            if let Some(group) = self.group.take() {
                let mut running = running();
                // One with nobody left in it is already ended.
                let _ = kill_process_group(group, Signal::KILL);
                running.retain(|other| *other != group);
            }
        }
    }

    /// End every program running now, for a process about to end that handles its own
    /// signals. None starts after.
    pub fn end_running() {
        let running = running();
        ENDING.store(true, Ordering::Relaxed);
        for group in running.iter() {
            let _ = kill_process_group(*group, Signal::KILL);
        }
    }

    /// Let a signal that ends this process end every program it is asking too. A
    /// group of its own is out of a terminal's Ctrl-C.
    pub(crate) fn end_with_this_process() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            let Ok(mut signals) = Signals::new([SIGINT, SIGTERM, SIGHUP]) else {
                return;
            };
            thread::spawn(move || {
                if let Some(signal) = signals.forever().next() {
                    end_running();
                    let _ = emulate_default_handler(signal);
                }
            });
        });
    }
}

#[cfg(windows)]
mod system {
    use std::ffi::c_void;
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::process::{Child, Command};
    use std::ptr::null;
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    /// The job of every program running now, or that no more may start.
    enum Programs {
        Running(Vec<Arc<OwnedHandle>>),
        Ending,
    }

    static PROGRAMS: Mutex<Programs> = Mutex::new(Programs::Running(Vec::new()));

    fn programs() -> MutexGuard<'static, Programs> {
        PROGRAMS.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn terminate(job: &OwnedHandle) {
        // SAFETY: the handle is open for as long as it is borrowed.
        unsafe { TerminateJobObject(job.as_raw_handle(), 1) };
    }

    pub struct Whole {
        job: Arc<OwnedHandle>,
    }

    impl Whole {
        pub fn start(command: &mut Command) -> io::Result<(Child, Whole)> {
            // Held while it starts, so that none starts unseen while all are ended.
            let mut programs = programs();
            let Programs::Running(running) = &mut *programs else {
                return Err(io::Error::other("this process is ending"));
            };
            let job = Arc::new(job()?);
            let mut first = command.spawn()?;
            // SAFETY: both handles are open, and owned here for the whole call.
            let joined =
                unsafe { AssignProcessToJobObject(job.as_raw_handle(), first.as_raw_handle()) };
            if joined == 0 {
                let refused = io::Error::last_os_error();
                // One that already ended needs no job.
                if first.try_wait()?.is_none() {
                    let _ = first.kill();
                    let _ = first.wait();
                    return Err(refused);
                }
            }
            running.push(Arc::clone(&job));
            Ok((first, Whole { job }))
        }

        pub fn first_has_ended(&self, first: &mut Child) -> bool {
            !matches!(first.try_wait(), Ok(None))
        }

        pub fn end(&mut self) {
            terminate(&self.job);
            if let Programs::Running(running) = &mut *programs() {
                running.retain(|other| !Arc::ptr_eq(other, &self.job));
            }
        }
    }

    /// A job Windows ends when its last handle closes, as this process's end does.
    fn job() -> io::Result<OwnedHandle> {
        // SAFETY: no attributes and no name are both allowed to be null.
        let handle = unsafe { CreateJobObjectW(null(), null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: it was just created, and nothing else owns it.
        let job = unsafe { OwnedHandle::from_raw_handle(handle) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: `limits` is the structure this class reads, of the size given.
        let set = unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast::<c_void>(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        match set {
            0 => Err(io::Error::last_os_error()),
            _ => Ok(job),
        }
    }

    /// End every program running now, for a process about to end that handles its own
    /// signals. None starts after.
    pub fn end_running() {
        let ended = std::mem::replace(&mut *programs(), Programs::Ending);
        if let Programs::Running(running) = ended {
            running.iter().for_each(|job| terminate(job));
        }
    }

    /// Closing the jobs, which this process's end does, already ends them.
    pub(crate) fn end_with_this_process() {}
}
