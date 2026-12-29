//! input-repeater: wrap a game launch and auto-repeat a held mouse/keyboard button.

mod bridge;
mod cli;
mod evdev;
mod focus;
mod keys;
mod repeater;
mod uinput;

use std::ffi::{OsStr, OsString};
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command, ExitStatus};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use bridge::Bridge;
use clap::Parser;
use evdev::DeviceInfo;
use focus::FocusWatcher;

use cli::Args;

static QUIET: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);

pub fn log(msg: impl AsRef<str>) {
    if !QUIET.load(Ordering::Relaxed) {
        eprintln!("input-repeater: {}", msg.as_ref());
    }
}

fn main() {
    let (args, command) = parse_cli();
    QUIET.store(args.quiet, Ordering::Relaxed);
    install_signal_handlers();

    let mut bridges: Vec<Bridge> = Vec::new();
    let result = run(&args, &command, &mut bridges);
    for bridge in &mut bridges {
        bridge.stop();
    }

    match result {
        Ok(code) => std::process::exit(code),
        Err(err) => {
            eprintln!("input-repeater: {err}");
            std::process::exit(1);
        }
    }
}

/// Split argv at the first `--` ourselves so everything after it is passed to
/// the game verbatim (including flags and a second `--`).
fn parse_cli() -> (Args, Vec<OsString>) {
    let mut argv: Vec<OsString> = std::env::args_os().collect();
    let command = match argv
        .iter()
        .position(|arg| arg.as_os_str() == OsStr::new("--"))
    {
        Some(pos) => {
            let command = argv.split_off(pos + 1);
            argv.truncate(pos);
            command
        }
        None => Vec::new(),
    };
    (Args::parse_from(argv), command)
}

fn install_signal_handlers() {
    extern "C" fn on_signal(_signal: libc::c_int) {
        STOP.store(true, Ordering::SeqCst);
    }
    let handler = on_signal as *const () as libc::sighandler_t;
    unsafe {
        libc::signal(libc::SIGTERM, handler);
        libc::signal(libc::SIGINT, handler);
        libc::signal(libc::SIGHUP, handler);
    }
}

fn run(args: &Args, command: &[OsString], bridges: &mut Vec<Bridge>) -> Result<i32, String> {
    let timing = args.timing()?;
    let matched: Vec<DeviceInfo> = evdev::find_devices()
        .into_iter()
        .filter(|info| info.has_key(args.button))
        .filter(|info| {
            args.device.is_empty()
                || args
                    .device
                    .iter()
                    .any(|filter| device_matches(info, filter))
        })
        .collect();

    if args.list {
        if matched.is_empty() {
            println!("No input devices with button {} found.", args.button);
        }
        for info in &matched {
            println!("{}  {}", info.path.display(), info.name);
        }
        return Ok(0);
    }

    if matched.is_empty() {
        let msg = format!("no input device with button {} found", args.button);
        if command.is_empty() {
            return Err(msg);
        }
        log(format!("{msg}; continuing anyway"));
    }

    let focused = Arc::new(AtomicBool::new(false));
    for info in matched {
        bridges.push(Bridge::spawn(
            info,
            args.button,
            timing.interval,
            timing.hold,
            Arc::clone(&focused),
        ));
    }

    let Some((program, rest)) = command.split_first() else {
        // Standalone mode has no game window to track; repeat normally.
        focused.store(true, Ordering::Release);
        while !STOP.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(100));
        }
        return Ok(0);
    };

    // Let the bridges create their virtual devices and grab the physical ones
    // before the game process starts.
    if !bridges.is_empty() {
        thread::sleep(Duration::from_millis(250));
    }

    let mut child = Command::new(program)
        .args(rest)
        .spawn()
        .map_err(|err| format!("failed to start {}: {err}", program.to_string_lossy()))?;

    // Repeating only happens while the active window belongs to the game.
    let _watcher = if bridges.is_empty() {
        None
    } else {
        Some(FocusWatcher::spawn(child.id(), Arc::clone(&focused)))
    };
    wait_for_child(&mut child)
}

fn device_matches(info: &DeviceInfo, filter: &str) -> bool {
    if info.path.as_os_str() == OsStr::new(filter) {
        return true;
    }
    if info
        .path
        .file_name()
        .is_some_and(|name| name == OsStr::new(filter))
    {
        return true;
    }
    info.name.to_lowercase().contains(&filter.to_lowercase())
}

fn wait_for_child(child: &mut Child) -> Result<i32, String> {
    let mut stopping = false;
    let mut kill_at: Option<Instant> = None;

    loop {
        if !stopping && STOP.load(Ordering::Relaxed) {
            stopping = true;
            unsafe {
                libc::kill(child.id() as libc::pid_t, libc::SIGTERM);
            }
            kill_at = Some(Instant::now() + Duration::from_secs(3));
        }

        match child
            .try_wait()
            .map_err(|err| format!("waiting for game failed: {err}"))?
        {
            Some(status) => return Ok(exit_code(status)),
            None => {
                if kill_at.is_some_and(|deadline| Instant::now() >= deadline) {
                    let _ = child.kill();
                    let status = child
                        .wait()
                        .map_err(|err| format!("waiting for game failed: {err}"))?;
                    return Ok(exit_code(status));
                }
                thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

fn exit_code(status: ExitStatus) -> i32 {
    status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or(0))
}
