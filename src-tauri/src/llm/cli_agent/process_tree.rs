//! Ending a CLI agent together with every helper it started.

#[cfg(windows)]
use std::path::PathBuf;
#[cfg(windows)]
use std::process::Stdio;

/// Resolve a Windows system binary from `%SystemRoot%\System32` — never via
/// PATH, which can be attacker-influenced through the environment.
#[cfg(windows)]
fn system_tool(name: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join("System32").join(name)
}

/// Kill the spawned process **tree**. Native CLIs may spawn helpers;
/// a bare `kill()` would orphan those mid-call and leave them holding
/// the captured pipes. `taskkill /T` walks the tree. On unix the child is
/// spawned in its own process group (`process_group(0)`), so `kill(-pgid)`
/// takes the grandchildren with it.
pub(super) async fn kill_process_tree(child: &mut tokio::process::Child) {
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        let _ = tokio::process::Command::new(system_tool("taskkill.exe"))
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(0x0800_0000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // pgid == pid (process_group(0) at spawn). Negative pid = whole
        // group; ESRCH just means it already exited.
        // SAFETY: `kill` takes two integers and touches no memory of ours; the
        // pid is of a child not yet reaped, so it was not reused.
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
    let _ = child.kill().await;
}

/// Sync variant for `Drop` — the cancel path aborts the `run_headless`
/// future, which tears down without an await point, so `taskkill`/`kill`
/// are invoked synchronously. Both calls are fast local operations.
fn kill_process_tree_sync(child: &mut tokio::process::Child) {
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new(system_tool("taskkill.exe"))
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(0x0800_0000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .output();
    }
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // SAFETY: as in `kill_process_tree` — two integers, unreaped child.
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
    // The direct child too — a no-op when the tree-kill already got it.
    let _ = child.start_kill();
}

/// RAII guard: while armed, dropping it kills the whole spawned process
/// tree. The cancel path aborts the `run_headless` future — without this
/// guard the drop would rely on `kill_on_drop`, which only reaches the
/// direct child and orphans the `.cmd` shim's `cmd.exe → node.exe`
/// grandchildren mid-call (AC-012-05). Stays armed through the success path
/// as well: a shim that exits but leaves a grandchild holding our pipes is
/// torn down with it.
pub(crate) struct ChildTreeGuard {
    child: tokio::process::Child,
    armed: bool,
}

impl ChildTreeGuard {
    pub(super) fn new(child: tokio::process::Child) -> Self {
        Self { child, armed: true }
    }

    /// The child was reaped: there is nothing left to end.
    pub(super) fn disarm(&mut self) {
        self.armed = false;
    }
}

impl std::ops::Deref for ChildTreeGuard {
    type Target = tokio::process::Child;
    fn deref(&self) -> &Self::Target {
        &self.child
    }
}

impl std::ops::DerefMut for ChildTreeGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.child
    }
}

impl Drop for ChildTreeGuard {
    fn drop(&mut self) {
        if self.armed {
            kill_process_tree_sync(&mut self.child);
        }
    }
}
