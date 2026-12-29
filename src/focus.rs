//! Tracks whether the launched game owns the currently focused window.
//!
//! Uses Hyprland's IPC socket to read the active window PID, then checks
//! whether that process is the game or one of its descendants (or the
//! gamescope process hosting the wrapper). If the game is not focused, the
//! repeater stays idle and the bridge forwards the button normally.

use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub struct FocusWatcher {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl FocusWatcher {
    /// `focused` starts false and is updated while the watcher runs.
    /// If Hyprland IPC is unavailable, focus gating is disabled (focused = true)
    /// so the wrapper still works on other environments.
    pub fn spawn(game_pid: u32, focused: Arc<AtomicBool>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let handle = thread::spawn(move || watch(game_pid, focused, thread_stop));
        Self {
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for FocusWatcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn watch(game_pid: u32, focused: Arc<AtomicBool>, stop: Arc<AtomicBool>) {
    let Some(socket) = find_socket() else {
        crate::log("Hyprland IPC socket not found; focus gating disabled (repeating globally)");
        focused.store(true, Ordering::Release);
        return;
    };

    let gamescope_pids = ancestor_gamescope_pids();

    while !stop.load(Ordering::Acquire) {
        let active_pid = active_window_pid(&socket);
        let is_focused = active_pid.is_some_and(|pid| {
            pid != 0 && (is_descendant(pid, game_pid) || gamescope_pids.contains(&pid))
        });
        focused.store(is_focused, Ordering::Release);
        thread::sleep(Duration::from_millis(50));
    }
}

fn find_socket() -> Option<PathBuf> {
    let signature = env::var("HYPRLAND_INSTANCE_SIGNATURE").ok();
    let runtime = env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);

    // Preferred path: $XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.socket.sock
    if let (Some(rt), Some(sig)) = (&runtime, &signature) {
        let candidate = rt.join("hypr").join(sig).join(".socket.sock");
        if candidate.exists() {
            return Some(candidate);
        }
    }
    // Legacy path: /tmp/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.socket.sock
    if let Some(sig) = &signature {
        let candidate = PathBuf::from("/tmp/hypr").join(sig).join(".socket.sock");
        if candidate.exists() {
            return Some(candidate);
        }
    }
    // Fallback: if the env var was stripped by the launcher, scan the usual dirs.
    if let Some(rt) = &runtime {
        if let Some(path) = scan_sockets(&rt.join("hypr")) {
            return Some(path);
        }
    }
    scan_sockets(&PathBuf::from("/tmp/hypr"))
}

fn scan_sockets(base: &PathBuf) -> Option<PathBuf> {
    let entries = fs::read_dir(base).ok()?;
    for entry in entries.flatten() {
        let candidate = entry.path().join(".socket.sock");
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

fn active_window_pid(socket: &PathBuf) -> Option<u32> {
    let mut stream = UnixStream::connect(socket).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_millis(300)))
        .ok()?;
    stream
        .set_write_timeout(Some(Duration::from_millis(300)))
        .ok()?;
    stream.write_all(b"j/activewindow").ok()?;

    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => out.extend_from_slice(&buf[..n]),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    let json = String::from_utf8_lossy(&out);
    json_pid(&json)
}

fn json_pid(json: &str) -> Option<u32> {
    let key = "\"pid\"";
    let key_pos = json.find(key)?;
    let rest = &json[key_pos + key.len()..];
    let colon = rest.find(':')?;
    let digits: String = rest[colon + 1..]
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse().ok()
    }
}

/// Returns (ppid, comm) from /proc/<pid>/stat.
fn read_stat(pid: u32) -> Option<(u32, String)> {
    let data = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let open = data.find('(')?;
    let close = data.rfind(')')?;
    let comm = data.get(open + 1..close)?.to_string();
    let rest = data.get(close + 1..)?;
    let ppid = rest.split_whitespace().nth(1)?.parse().ok()?;
    Some((ppid, comm))
}

fn is_descendant(pid: u32, ancestor: u32) -> bool {
    let mut current = pid;
    for _ in 0..128 {
        if current == ancestor {
            return true;
        }
        if current <= 1 {
            return false;
        }
        match read_stat(current) {
            Some((ppid, _)) if ppid != current => current = ppid,
            _ => return false,
        }
    }
    false
}

fn ancestor_gamescope_pids() -> Vec<u32> {
    let mut pids = Vec::new();
    let mut current = std::process::id();
    for _ in 0..128 {
        if current <= 1 {
            break;
        }
        let Some((ppid, comm)) = read_stat(current) else {
            break;
        };
        if comm.contains("gamescope") {
            pids.push(current);
        }
        if ppid == 0 || ppid == current {
            break;
        }
        current = ppid;
    }
    pids
}
