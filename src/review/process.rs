//! Bounded output, I/O threads and lifetimes for preview Git scans.
use std::{
    io::{Read, Write},
    process::{Command, Output, Stdio},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

// Hold the permit until both pipe workers exit. If an inherited pipe
// survives the direct child, a timeout cannot start unlimited replacements.
struct Permit(&'static AtomicUsize);
impl Permit {
    fn acquire(
        active: &'static AtomicUsize,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Arc<Self>, String> {
        let start = Instant::now();
        loop {
            if cancelled() {
                return Err("Cancelled".into());
            }
            if active
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                    (n < 8).then_some(n + 1)
                })
                .is_ok()
            {
                return Ok(Arc::new(Self(active)));
            }
            if start.elapsed() >= Duration::from_secs(2) {
                return Err("Preview workers busy. Try again shortly.".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

struct ChildGuard(std::process::Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
pub(super) fn collect(
    cmd: &mut Command,
    limit: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Output, String> {
    exchange(cmd, None, limit, cancelled)
}

// Drain the output concurrently with any input. Git echoes missing specifications,
// so even a batch of names can otherwise fill both pipes and stall the worker.
pub(super) fn exchange(
    cmd: &mut Command,
    request: Option<Vec<u8>>,
    limit: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Output, String> {
    static ACTIVE: AtomicUsize = AtomicUsize::new(0);
    if limit > 32 * 1024 * 1024 || request.as_ref().is_some_and(|b| b.len() > 1024 * 1024) {
        return Err("Git preview request exceeds the resource budget".into());
    }
    let permit = Permit::acquire(&ACTIVE, cancelled)?;
    let mut guard = ChildGuard(
        cmd.stdin(if request.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Git unavailable")?,
    );
    let child = &mut guard.0;
    let started = Instant::now();
    let input = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::sync_channel(1);
    let output_permit = permit.clone();
    let reader = std::thread::Builder::new()
        .name("Preview Git output".into())
        .spawn(move || {
            let _permit = output_permit;
            let mut bytes = Vec::new();
            let result = input
                .take(limit as u64 + 1)
                .read_to_end(&mut bytes)
                .map(|_| bytes);
            let _ = tx.send(result);
        })
        .map_err(|_| "Cannot read Git output")?;
    let writer = if let Some(bytes) = request {
        let mut pipe = child.stdin.take().ok_or("Missing Git input pipe")?;
        Some(
            std::thread::Builder::new()
                .name("Preview Git input".into())
                .spawn(move || {
                    let _permit = permit;
                    pipe.write_all(&bytes)
                })
                .map_err(|_| "Cannot send Git input")?,
        )
    } else {
        None
    };
    let check = || {
        if cancelled() {
            Err("Cancelled")
        } else if started.elapsed() >= Duration::from_secs(30) {
            Err("Git preview timed out")
        } else {
            Ok(())
        }
    };
    let stdout = loop {
        check()?;
        match rx.recv_timeout(Duration::from_millis(40)) {
            Ok(Ok(data)) if data.len() <= limit => break data,
            Ok(Ok(_)) => return Err(format!("Git preview exceeded {limit} bytes")),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            _ => return Err("Cannot read Git output".into()),
        }
    };
    reader.join().map_err(|_| "Cannot read Git output")?;
    loop {
        check()?;
        if writer.as_ref().is_some_and(|t| !t.is_finished()) {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        }
        if let Some(status) = child.try_wait().map_err(|_| "Cannot finish Git preview")? {
            if let Some(writer) = writer {
                writer
                    .join()
                    .map_err(|_| "Git input thread interrupted")?
                    .map_err(|_| "Cannot write Git input")?;
            }
            return Ok(Output {
                status,
                stdout,
                stderr: vec![],
            });
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn permits_follow_the_last_pipe_and_limits_apply_before_spawn() {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let permits = (0..8)
        .map(|_| Permit::acquire(&COUNT, &|| false).unwrap())
        .collect::<Vec<_>>();
    let pipe = permits[0].clone();
    drop(permits);
    assert_eq!(COUNT.load(Ordering::Acquire), 1);
    drop(pipe);
    assert_eq!(COUNT.load(Ordering::Acquire), 0);
    let mut cmd = Command::new("unavailable-preview-command");
    assert!(collect(&mut cmd, usize::MAX, &|| false)
        .unwrap_err()
        .contains("budget"));
    assert!(
        exchange(&mut cmd, Some(vec![0; 1024 * 1024 + 1]), 4, &|| false)
            .unwrap_err()
            .contains("budget")
    );
}

#[test]
fn cancelled_or_oversize_git_output() {
    let dir = tempfile::tempdir().unwrap();
    let make = || {
        let mut cmd = super::preview_git(dir.path());
        cmd.arg("--version");
        cmd
    };
    assert_eq!(collect(&mut make(), 64, &|| true).unwrap_err(), "Cancelled");
    assert!(collect(&mut make(), 1, &|| false)
        .unwrap_err()
        .contains("exceeded"));
    assert!(collect(&mut make(), 1024, &|| false)
        .unwrap()
        .status
        .success());
    let called = std::cell::Cell::new(false);
    assert_eq!(
        collect(&mut make(), 1024, &|| called.replace(true)).unwrap_err(),
        "Cancelled"
    );
}

#[test]
fn preview_git_is_local_and_drops_parent_checkout_overrides() {
    use std::ffi::OsStr;
    let dir = tempfile::tempdir().unwrap();
    let cmd = super::preview_git(dir.path());
    let env = cmd.get_envs().collect::<std::collections::BTreeMap<_, _>>();
    for name in [
        "GIT_DIR",
        "GIT_INDEX_FILE",
        "GIT_CONFIG_PARAMETERS",
        "GIT_SSH_COMMAND",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    ] {
        assert_eq!(env.get(OsStr::new(name)), Some(&None));
    }
    assert_eq!(env[OsStr::new("GIT_ALLOW_PROTOCOL")], Some(OsStr::new("")));
}
