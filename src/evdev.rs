//! Minimal Linux evdev/uinput bindings and device discovery.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

pub const EV_SYN: u16 = 0x00;
pub const EV_KEY: u16 = 0x01;
pub const EV_REL: u16 = 0x02;

pub const REL_MAX: u16 = 0x0f;

pub const KEY_MAX: u16 = 0x2ff;

pub const EV_BITS_LEN: usize = 8;
pub const KEY_BITS_LEN: usize = (KEY_MAX as usize / 8) + 1;
pub const REL_BITS_LEN: usize = (REL_MAX as usize / 8) + 1;

pub const VIRTUAL_MARKER: &str = "(repeat-mouse-button)";

/// Kernel `struct input_event`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct InputEvent {
    pub tv_sec: libc::c_long,
    pub tv_usec: libc::c_long,
    pub type_: u16,
    pub code: u16,
    pub value: i32,
}

impl InputEvent {
    pub fn new(type_: u16, code: u16, value: i32) -> Self {
        Self {
            tv_sec: 0,
            tv_usec: 0,
            type_,
            code,
            value,
        }
    }
}

pub const EVENT_SIZE: usize = std::mem::size_of::<InputEvent>();

/// Kernel `struct input_id`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct InputId {
    pub bustype: u16,
    pub vendor: u16,
    pub product: u16,
    pub version: u16,
}

// ioctl encoding (asm-generic/ioctl.h)
const IOC_READ: u64 = 2;
const IOC_WRITE: u64 = 1;

const fn ioc(dir: u64, typ: u8, nr: u8, size: usize) -> libc::c_ulong {
    ((dir << 30) | ((size as u64) << 16) | ((typ as u64) << 8) | nr as u64) as libc::c_ulong
}

const fn ior(typ: u8, nr: u8, size: usize) -> libc::c_ulong {
    ioc(IOC_READ, typ, nr, size)
}

const fn iow(typ: u8, nr: u8, size: usize) -> libc::c_ulong {
    ioc(IOC_WRITE, typ, nr, size)
}

const fn io(typ: u8, nr: u8) -> libc::c_ulong {
    ioc(0, typ, nr, 0)
}

const E: u8 = b'E';
const U: u8 = b'U';

const fn eviocgbit_req(ev: u16, size: usize) -> libc::c_ulong {
    ior(E, 0x20 + ev as u8, size)
}

const EVIOCGNAME: libc::c_ulong = ior(E, 0x06, 256);
const EVIOCGID: libc::c_ulong = ior(E, 0x02, 8);
const EVIOCGRAB: libc::c_ulong = iow(E, 0x90, 4);

pub const UI_DEV_CREATE: libc::c_ulong = io(U, 1);
pub const UI_DEV_DESTROY: libc::c_ulong = io(U, 2);
pub const UI_DEV_SETUP: libc::c_ulong = iow(U, 3, 92);
pub const UI_SET_EVBIT: libc::c_ulong = iow(U, 100, 4);
pub const UI_SET_KEYBIT: libc::c_ulong = iow(U, 101, 4);
pub const UI_SET_RELBIT: libc::c_ulong = iow(U, 102, 4);

pub(crate) fn ioctl_int(fd: RawFd, req: libc::c_ulong, value: libc::c_int) -> io::Result<()> {
    let r = unsafe { libc::ioctl(fd, req, value) };
    if r < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub(crate) fn ioctl_ptr<T>(fd: RawFd, req: libc::c_ulong, ptr: *mut T) -> io::Result<()> {
    let r = unsafe { libc::ioctl(fd, req, ptr) };
    if r < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn ioctl_buf(fd: RawFd, req: libc::c_ulong, buf: &mut [u8]) -> io::Result<()> {
    ioctl_ptr(fd, req, buf.as_mut_ptr())
}

fn bit_get(buf: &[u8], bit: usize) -> bool {
    buf.get(bit / 8)
        .is_some_and(|byte| (byte >> (bit % 8)) & 1 != 0)
}

/// Iterate the set bit indices in an evdev capability bitmap.
pub fn set_bits(buf: &[u8], limit: usize) -> impl Iterator<Item = u16> + '_ {
    (0..limit)
        .filter(move |&bit| bit_get(buf, bit))
        .map(|bit| bit as u16)
}

fn get_bits(fd: RawFd, ev: u16, len: usize) -> io::Result<Vec<u8>> {
    let mut buf = vec![0u8; len];
    ioctl_buf(fd, eviocgbit_req(ev, len), &mut buf)?;
    Ok(buf)
}

fn evdev_name(fd: RawFd) -> io::Result<String> {
    let mut buf = [0u8; 256];
    ioctl_buf(fd, EVIOCGNAME, &mut buf)?;
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    Ok(String::from_utf8_lossy(&buf[..end]).into_owned())
}

fn evdev_id(fd: RawFd) -> io::Result<InputId> {
    let mut id = InputId::default();
    ioctl_ptr(fd, EVIOCGID, &mut id)?;
    Ok(id)
}

#[derive(Clone, Debug)]
pub struct DeviceInfo {
    pub path: PathBuf,
    pub name: String,
    pub key_bits: Vec<u8>,
    pub rel_bits: Vec<u8>,
    pub input_id: InputId,
}

impl DeviceInfo {
    pub fn has_key(&self, code: u16) -> bool {
        bit_get(&self.key_bits, code as usize)
    }
}

fn probe_device(path: &Path) -> Option<DeviceInfo> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let fd = file.as_raw_fd();

    let ev_bits = get_bits(fd, 0, EV_BITS_LEN).ok()?;
    if !bit_get(&ev_bits, EV_KEY as usize) {
        return None;
    }

    let key_bits = get_bits(fd, EV_KEY, KEY_BITS_LEN).ok()?;
    let rel_bits = if bit_get(&ev_bits, EV_REL as usize) {
        get_bits(fd, EV_REL, REL_BITS_LEN).unwrap_or_else(|_| vec![0u8; REL_BITS_LEN])
    } else {
        vec![0u8; REL_BITS_LEN]
    };

    let name = evdev_name(fd).unwrap_or_else(|_| {
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string())
    });
    if name.contains(VIRTUAL_MARKER) {
        return None;
    }

    Some(DeviceInfo {
        path: path.to_path_buf(),
        name,
        key_bits,
        rel_bits,
        input_id: evdev_id(fd).unwrap_or_default(),
    })
}

fn event_number(path: &Path) -> u32 {
    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("event"))
        .and_then(|num| num.parse().ok())
        .unwrap_or(u32::MAX)
}

/// All readable evdev devices that support EV_KEY, in eventN order.
pub fn find_devices() -> Vec<DeviceInfo> {
    let entries = match fs::read_dir("/dev/input") {
        Ok(entries) => entries,
        Err(_) => return Vec::new(),
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| event_number(path) != u32::MAX)
        .collect();
    paths.sort_by_key(|path| event_number(path));
    paths.iter().filter_map(|path| probe_device(path)).collect()
}

/// Physical input device grabbed exclusively for the duration of the game.
pub struct GrabbedDevice {
    file: File,
}

impl GrabbedDevice {
    pub fn open(info: &DeviceInfo) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&info.path)?;
        ioctl_int(file.as_raw_fd(), EVIOCGRAB, 1)?;
        Ok(Self { file })
    }

    pub fn fd(&self) -> RawFd {
        self.file.as_raw_fd()
    }

    pub fn read_events(&self) -> io::Result<Vec<InputEvent>> {
        let mut buf = vec![0u8; EVENT_SIZE * 170];
        loop {
            let n = unsafe {
                libc::read(
                    self.file.as_raw_fd(),
                    buf.as_mut_ptr().cast::<libc::c_void>(),
                    buf.len(),
                )
            };
            if n < 0 {
                let err = io::Error::last_os_error();
                if err.raw_os_error() == Some(libc::EINTR) {
                    continue;
                }
                return Err(err);
            }
            if n == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "input device closed",
                ));
            }
            let count = n as usize / EVENT_SIZE;
            let mut events = Vec::with_capacity(count);
            for i in 0..count {
                let event = unsafe {
                    std::ptr::read_unaligned(buf.as_ptr().add(i * EVENT_SIZE).cast::<InputEvent>())
                };
                events.push(event);
            }
            return Ok(events);
        }
    }
}

impl Drop for GrabbedDevice {
    fn drop(&mut self) {
        let _ = ioctl_int(self.file.as_raw_fd(), EVIOCGRAB, 0);
    }
}

/// Wait until `fd` has input to read, or the timeout expires.
pub fn wait_readable(fd: RawFd, timeout_ms: i32) -> io::Result<bool> {
    let mut pfd = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    let r = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
    if r < 0 {
        let err = io::Error::last_os_error();
        if err.raw_os_error() == Some(libc::EINTR) {
            return Ok(false);
        }
        return Err(err);
    }
    if r == 0 {
        return Ok(false);
    }
    if pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
        return Err(io::Error::new(
            io::ErrorKind::BrokenPipe,
            "input device disconnected",
        ));
    }
    Ok(pfd.revents & libc::POLLIN != 0)
}
