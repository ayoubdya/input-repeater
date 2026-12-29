//! Press/release repeat timing while a button is held.

use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::uinput::UinputDevice;

#[derive(Default)]
struct State {
    held: bool,
    stopping: bool,
}

pub struct Repeater {
    shared: Arc<(Mutex<State>, Condvar)>,
    handle: Option<JoinHandle<()>>,
}

impl Repeater {
    pub fn spawn(uinput: Arc<UinputDevice>, code: u16, interval: Duration, hold: Duration) -> Self {
        let shared = Arc::new((Mutex::new(State::default()), Condvar::new()));
        let worker = Arc::clone(&shared);
        let handle = thread::spawn(move || repeat_loop(&worker, &uinput, code, interval, hold));
        Self {
            shared,
            handle: Some(handle),
        }
    }

    pub fn set_held(&self, held: bool) {
        let (lock, cvar) = &*self.shared;
        let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
        state.held = held;
        cvar.notify_all();
    }

    pub fn stop(&mut self) {
        let Some(handle) = self.handle.take() else {
            return;
        };
        {
            let (lock, cvar) = &*self.shared;
            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
            state.held = false;
            state.stopping = true;
            cvar.notify_all();
        }
        let _ = handle.join();
    }
}

impl Drop for Repeater {
    fn drop(&mut self) {
        self.stop();
    }
}

fn repeat_loop(
    shared: &(Mutex<State>, Condvar),
    uinput: &UinputDevice,
    code: u16,
    interval: Duration,
    hold: Duration,
) {
    let (lock, cvar) = shared;
    loop {
        {
            let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
            while !state.held && !state.stopping {
                state = cvar.wait(state).unwrap_or_else(|e| e.into_inner());
            }
            if state.stopping {
                return;
            }
        }

        loop {
            {
                let state = lock.lock().unwrap_or_else(|e| e.into_inner());
                if state.stopping || !state.held {
                    break;
                }
            }
            if uinput.emit_key(code, 1).is_err() {
                return;
            }
            if wait_while_held(lock, cvar, hold) {
                let _ = uinput.emit_key(code, 0);
                break;
            }
            if uinput.emit_key(code, 0).is_err() {
                return;
            }
            if wait_while_held(lock, cvar, interval.saturating_sub(hold)) {
                break;
            }
        }
    }
}

/// Wait up to `duration`. Returns true if the button was released or we are stopping.
fn wait_while_held(lock: &Mutex<State>, cvar: &Condvar, duration: Duration) -> bool {
    let deadline = Instant::now() + duration;
    let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
    while !state.stopping && state.held {
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        let (guard, _) = cvar
            .wait_timeout(state, deadline - now)
            .unwrap_or_else(|e| e.into_inner());
        state = guard;
    }
    true
}
