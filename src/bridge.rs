//! Bridges one physical input device into a virtual one, intercepting the target button.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::evdev::{self, DeviceInfo, EV_KEY, EV_REL, EV_SYN};
use crate::repeater::Repeater;
use crate::uinput::UinputDevice;

pub struct Bridge {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Bridge {
    pub fn spawn(
        info: DeviceInfo,
        button: u16,
        interval: Duration,
        hold: Duration,
        focused: Arc<AtomicBool>,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let handle =
            thread::spawn(move || run_bridge(info, button, interval, hold, focused, thread_stop));
        Self {
            stop,
            handle: Some(handle),
        }
    }

    pub fn stop(&mut self) {
        let Some(handle) = self.handle.take() else {
            return;
        };
        self.stop.store(true, Ordering::Release);
        let _ = handle.join();
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_bridge(
    info: DeviceInfo,
    button: u16,
    interval: Duration,
    hold: Duration,
    focused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) {
    let setup = (|| -> io::Result<(evdev::GrabbedDevice, Arc<UinputDevice>)> {
        let uinput = Arc::new(UinputDevice::create(&info)?);
        let device = evdev::GrabbedDevice::open(&info)?;
        Ok((device, uinput))
    })();

    let (device, uinput) = match setup {
        Ok(pair) => pair,
        Err(err) => {
            crate::log(format!(
                "cannot use {} ({}): {err}; check that your user is in the 'input' group and /dev/uinput is accessible",
                info.name,
                info.path.display()
            ));
            return;
        }
    };

    crate::log(format!(
        "active on {} ({}): repeating button {} every {} ms (hold {} ms)",
        info.name,
        info.path.display(),
        button,
        interval.as_secs_f64() * 1000.0,
        hold.as_secs_f64() * 1000.0
    ));

    let repeater = Repeater::spawn(Arc::clone(&uinput), button, interval, hold);
    let mut pending: Vec<(u16, u16, i32)> = Vec::new();
    let mut intercepting = false;
    let mut last_focus = focused.load(Ordering::Acquire);

    'outer: while !stop.load(Ordering::Acquire) {
        // If focus changes while the physical button is still held, stop the
        // synthetic repeats outside the game and resume when it regains focus.
        let now_focused = focused.load(Ordering::Acquire);
        if now_focused != last_focus {
            last_focus = now_focused;
            if intercepting {
                repeater.set_held(now_focused);
            }
        }

        match evdev::wait_readable(device.fd(), 50) {
            Ok(true) => {}
            Ok(false) => continue,
            Err(_) => break,
        }

        let events = match device.read_events() {
            Ok(events) => events,
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => continue,
            Err(_) => break,
        };

        for ev in events {
            if ev.type_ == EV_KEY && ev.code == button {
                match ev.value {
                    1 => {
                        let is_focused = focused.load(Ordering::Acquire);
                        last_focus = is_focused;
                        if is_focused {
                            // Game has focus: swallow the physical press and repeat it.
                            intercepting = true;
                            repeater.set_held(true);
                        } else {
                            // Not in the game: forward the press untouched.
                            pending.push((EV_KEY, button, 1));
                        }
                    }
                    0 => {
                        if intercepting {
                            repeater.set_held(false);
                            intercepting = false;
                        } else {
                            pending.push((EV_KEY, button, 0));
                        }
                    }
                    _ => {
                        // Kernel autorepeat: ignore while we generate our own,
                        // forward it otherwise so normal desktop key repeat works.
                        if !intercepting {
                            pending.push((EV_KEY, button, ev.value));
                        }
                    }
                }
                continue;
            }

            match ev.type_ {
                EV_SYN => {
                    if !pending.is_empty() {
                        if uinput.write_events(&pending).is_err() {
                            break 'outer;
                        }
                        pending.clear();
                    }
                }
                EV_KEY | EV_REL => pending.push((ev.type_, ev.code, ev.value)),
                _ => {}
            }
        }
    }
    // Dropping `repeater` here stops its thread and emits a final release if needed.
}
