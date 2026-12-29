//! Virtual uinput mouse/keyboard that mirrors a physical device.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use crate::evdev::{self, DeviceInfo, InputEvent, InputId, EVENT_SIZE, EV_KEY, EV_REL, EV_SYN};

#[repr(C)]
struct UinputSetup {
    id: InputId,
    name: [u8; 80],
    ff_effects_max: u32,
}

fn virtual_name(name: &str) -> [u8; 80] {
    let marker = evdev::VIRTUAL_MARKER.as_bytes();
    let mut out = [0u8; 80];
    let base = name.as_bytes();
    let max_base = 80 - marker.len() - 1;
    let base_len = base.len().min(max_base);
    out[..base_len].copy_from_slice(&base[..base_len]);
    out[base_len] = b' ';
    out[base_len + 1..base_len + 1 + marker.len()].copy_from_slice(marker);
    out
}

pub struct UinputDevice {
    file: File,
    lock: Mutex<()>,
}

impl UinputDevice {
    pub fn create(info: &DeviceInfo) -> io::Result<Self> {
        let file = OpenOptions::new().write(true).open("/dev/uinput")?;
        let fd = file.as_raw_fd();

        evdev::ioctl_int(fd, evdev::UI_SET_EVBIT, EV_KEY as libc::c_int)?;
        evdev::ioctl_int(fd, evdev::UI_SET_EVBIT, EV_REL as libc::c_int)?;

        for bit in evdev::set_bits(&info.key_bits, evdev::KEY_MAX as usize + 1) {
            evdev::ioctl_int(fd, evdev::UI_SET_KEYBIT, bit as libc::c_int)?;
        }
        for bit in evdev::set_bits(&info.rel_bits, evdev::REL_MAX as usize + 1) {
            evdev::ioctl_int(fd, evdev::UI_SET_RELBIT, bit as libc::c_int)?;
        }

        let setup = UinputSetup {
            id: info.input_id,
            name: virtual_name(&info.name),
            ff_effects_max: 0,
        };
        evdev::ioctl_ptr(
            fd,
            evdev::UI_DEV_SETUP,
            &setup as *const UinputSetup as *mut UinputSetup,
        )?;
        evdev::ioctl_int(fd, evdev::UI_DEV_CREATE, 0)?;

        // Give the compositor a moment to see the new device before we grab the old one.
        thread::sleep(Duration::from_millis(150));

        Ok(Self {
            file,
            lock: Mutex::new(()),
        })
    }

    pub fn emit_key(&self, code: u16, value: i32) -> io::Result<()> {
        self.write_events(&[(EV_KEY, code, value)])
    }

    /// Write a full report (events followed by EV_SYN) atomically with respect to other threads.
    pub fn write_events(&self, events: &[(u16, u16, i32)]) -> io::Result<()> {
        if events.is_empty() {
            return Ok(());
        }
        let mut out = Vec::with_capacity(events.len() + 1);
        for &(type_, code, value) in events {
            out.push(InputEvent::new(type_, code, value));
        }
        out.push(InputEvent::new(EV_SYN, 0, 0));

        let bytes = unsafe {
            std::slice::from_raw_parts(out.as_ptr().cast::<u8>(), out.len() * EVENT_SIZE)
        };
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        write_all(self.file.as_raw_fd(), bytes)
    }
}

impl Drop for UinputDevice {
    fn drop(&mut self) {
        let _ = evdev::ioctl_int(self.file.as_raw_fd(), evdev::UI_DEV_DESTROY, 0);
    }
}

fn write_all(fd: RawFd, mut buf: &[u8]) -> io::Result<()> {
    while !buf.is_empty() {
        let n = unsafe { libc::write(fd, buf.as_ptr().cast::<libc::c_void>(), buf.len()) };
        if n < 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            return Err(err);
        }
        buf = &buf[n as usize..];
    }
    Ok(())
}
