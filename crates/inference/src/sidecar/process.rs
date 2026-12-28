//! One llama-server process: started on a free local port, its output captured into the log, killed with
//! the app (a Windows job object closes it even when the app itself crashes).

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use diagnostics::{ai_text, log, Level, Origin};
use serde_json::json;

use super::http;
use crate::backend::{BackendError, Cancel};

/// Lines of output kept for the log line written when a server exits.
const TAIL_LINES: usize = 40;

/// How long an exit waits for the output readers to reach the end of the pipes. A helper process that
/// inherited the pipes can hold them open after the server has gone, so the wait is bounded and the tail is read
/// as it is (ticket 12).
const READER_WAIT: Duration = Duration::from_secs(1);

/// How often a load looks whether the engine has exited, or the load was cancelled, while a health probe waits.
const EXIT_POLL: Duration = Duration::from_millis(50);

pub(crate) struct Server {
    pub role: &'static str,
    pub port: u16,
    child: Child,
    tail: Arc<Mutex<VecDeque<String>>>,
    /// Each output reader holds a sender until its pipe closes; the exit waits on this for at most READER_WAIT.
    readers_done: Option<Receiver<()>>,
    #[cfg(windows)]
    _job: Option<job::Job>,
    exit_logged: bool,
}

fn free_port() -> io::Result<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

/// A line of sidecar output as the log keeps it. llama.cpp's own diagnostics are code-written and kept;
/// anything that looks like it carries request text (JSON or quotes) is treated as AI text (ADR 0021).
fn loggable(line: &str) -> serde_json::Value {
    let verbose = diagnostics::global().is_some_and(|l| l.verbose_ai());
    if line.contains('{') || line.contains('"') {
        ai_text(verbose, line)
    } else {
        let cut: String = line.chars().take(400).collect();
        serde_json::Value::String(cut)
    }
}

fn level_of(line: &str) -> Level {
    let lower = line.to_ascii_lowercase();
    if lower.contains("error") || lower.contains("failed") || lower.contains("warn") {
        Level::Warn
    } else {
        Level::Debug
    }
}

fn capture(
    role: &'static str,
    source: impl Read + Send + 'static,
    tail: Arc<Mutex<VecDeque<String>>>,
    done: Sender<()>,
) {
    thread::spawn(move || {
        // Dropping `done` when the reader ends is what tells the exit that the pipe has closed.
        let _done = done;
        for line in BufReader::new(source).lines() {
            let Ok(line) = line else { break };
            let line = line.trim_end().to_string();
            if line.is_empty() {
                continue;
            }
            log(
                level_of(&line),
                Origin::Sidecar,
                "sidecar_output",
                json!({ "role": role, "line": loggable(&line) }),
            );
            let mut tail = tail.lock().unwrap_or_else(|e| e.into_inner());
            if tail.len() == TAIL_LINES {
                tail.pop_front();
            }
            tail.push_back(line);
        }
    });
}

/// How a backend's server is started: the backend's id (for the log), and the environment variable that
/// restricts the server to one GPU (ticket 07).
pub(crate) struct Launch {
    pub backend: String,
    pub server_device: String,
    pub visible_env: String,
}

/// Asks /health once on a thread of its own and sends whether it answered 200. A probe nobody waits for any more
/// ends by itself: its connect and its read are each capped at two seconds.
fn health_probe(port: u16) -> Receiver<bool> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let reply = http::request(port, "GET", "/health", None, Duration::from_secs(2));
        let _ = tx.send(matches!(reply, Ok((200, _))));
    });
    rx
}

impl Server {
    /// Starts llama-server with these arguments on the GPU `gpu_index` of the launch's backend.
    pub fn spawn(
        role: &'static str,
        exe: &Path,
        args: &[String],
        launch: &Launch,
        gpu_index: u32,
    ) -> Result<Server, BackendError> {
        let port = free_port().map_err(|e| BackendError::LoadFailed {
            detail: format!("no free local port: {e}"),
        })?;
        let mut command = Command::new(exe);
        command
            .args(args)
            .args(["--host", "127.0.0.1", "--port", &port.to_string()])
            // Only the chosen GPU is visible, so it is always the backend's first device to llama.cpp.
            .env(&launch.visible_env, gpu_index.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn().map_err(|e| BackendError::LoadFailed {
            detail: format!("could not start the inference engine: {}", e.kind()),
        })?;
        #[cfg(windows)]
        let job = job::Job::kill_on_close(&child);
        let tail = Arc::new(Mutex::new(VecDeque::new()));
        let (done_tx, done_rx) = mpsc::channel();
        if let Some(out) = child.stdout.take() {
            capture(role, out, tail.clone(), done_tx.clone());
        }
        if let Some(err) = child.stderr.take() {
            capture(role, err, tail.clone(), done_tx.clone());
        }
        drop(done_tx);
        log(
            Level::Info,
            Origin::Sidecar,
            "sidecar_start",
            json!({
                "role": role,
                "backend": launch.backend,
                "pid": child.id(),
                "port": port,
                "gpu_index": gpu_index
            }),
        );
        Ok(Server {
            role,
            port,
            child,
            tail,
            readers_done: Some(done_rx),
            #[cfg(windows)]
            _job: job,
            exit_logged: false,
        })
    }

    /// The exit code when the process has ended, None while it runs. Never waits.
    pub fn exited(&mut self) -> Option<Option<i32>> {
        match self.child.try_wait() {
            Ok(Some(status)) => Some(status.code()),
            Ok(None) => None,
            Err(_) => Some(None),
        }
    }

    /// Once the process has ended: gives its output readers up to READER_WAIT to finish, then logs the exit once
    /// with the last lines of output. It waits, so it must not run with the backend lock held.
    pub fn settle(&mut self) {
        if self.exit_logged || self.exited().is_none() {
            return;
        }
        self.exit_logged = true;
        if let Some(done) = self.readers_done.take() {
            // Returns at once when both pipes have closed; otherwise after READER_WAIT, with the tail as it is.
            let _ = done.recv_timeout(READER_WAIT);
        }
        let tail: Vec<serde_json::Value> = self
            .tail
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|l| loggable(l))
            .collect();
        log(
            Level::Error,
            Origin::Sidecar,
            "sidecar_exit",
            json!({ "role": self.role, "exit": self.exited().flatten(), "last_lines": tail }),
        );
    }

    /// The last lines the engine printed, one per line, for the error of a crash.
    pub fn output(&self) -> String {
        self.tail
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Waits for /health to answer 200, failing with `Crashed` if the process dies first and with `Cancelled`
    /// when `cancel` fires while it waits (ticket 28). Neither waits for the probe in flight: on Windows a connect
    /// to a port the engine has not bound yet takes its whole limit to fail.
    pub fn wait_ready(&mut self, limit: Duration, cancel: &Cancel) -> Result<(), BackendError> {
        let started = Instant::now();
        let mut probe = health_probe(self.port);
        loop {
            if let Some(exit) = self.exited() {
                self.settle();
                return Err(BackendError::Crashed {
                    exit,
                    output: self.output(),
                });
            }
            if cancel.is_cancelled() {
                return Err(BackendError::Cancelled);
            }
            match probe.recv_timeout(EXIT_POLL) {
                Ok(true) => return Ok(()),
                Err(RecvTimeoutError::Timeout) => continue,
                Ok(false) | Err(RecvTimeoutError::Disconnected) => {}
            }
            if started.elapsed() > limit {
                return Err(BackendError::LoadFailed {
                    detail: format!(
                        "the {} model did not become ready within {} s",
                        self.role,
                        limit.as_secs()
                    ),
                });
            }
            thread::sleep(Duration::from_millis(200));
            probe = health_probe(self.port);
        }
    }

    /// Ends the process.
    pub fn stop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
            log(
                Level::Info,
                Origin::Sidecar,
                "sidecar_stop",
                json!({ "role": self.role }),
            );
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(windows)]
mod job {
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    /// A job object that kills its process when the last handle closes: when the server is dropped, or
    /// when the app exits for any reason.
    pub(crate) struct Job(HANDLE);

    // SAFETY: a job handle may be used and closed from any thread.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        pub(crate) fn kill_on_close(child: &Child) -> Option<Job> {
            // SAFETY: plain Win32 calls on handles we own; the process handle is valid while `child` lives.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return None;
                }
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let set = SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const std::ffi::c_void,
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                let assigned = AssignProcessToJobObject(job, child.as_raw_handle() as HANDLE);
                if set == 0 || assigned == 0 {
                    CloseHandle(job);
                    return None;
                }
                Some(Job(job))
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle came from CreateJobObjectW and is closed once.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}
