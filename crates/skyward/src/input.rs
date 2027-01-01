use anyhow::{anyhow, Context, Result};
use evdev::raw_stream::RawDevice;
use evdev::{AbsoluteAxisCode, EventSummary, InputEvent, KeyCode, PropType, SynchronizationCode};
use skyward_config::Write;
use skyward_sys::sleep::Wakeful;
use skyward_ui::app::{KbdKey, Key, Touch};
use skyward_ui::slots::Slots;
use std::collections::HashSet;
use std::ffi::CString;
use std::fs;
use std::io::{self, ErrorKind};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::path::PathBuf;

mod coordinates;

pub enum Event {
    /// A touch and when the panel reported it, on [`monotonic_ms`]'s clock.
    Touch(Touch, u64),
    /// A button going down, or coming back up.
    Key(Key, bool),
    /// A key from a keyboard plugged in or docked: what it typed, and
    /// whether Ctrl was held.
    Keyboard(KbdKey, bool),
}

/// Milliseconds on the monotonic clock, which the touch panel stamps its
/// events with.
pub fn monotonic_ms() -> u64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    let rc = unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    assert_eq!(rc, 0, "read the monotonic clock");
    ts.tv_sec as u64 * 1000 + ts.tv_nsec as u64 / 1_000_000
}

fn set_nonblocking(fd: RawFd) -> io::Result<()> {
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

const KEYS: [KeyCode; 4] = [KeyCode::KEY_POWER, KeyCode::KEY_VOLUMEUP, KeyCode::KEY_VOLUMEDOWN, KeyCode::KEY_BACK];

/// What a key of a keyboard plugged in types in the US layout, as the
/// character it gives, or the key named where it is not a character. A
/// key that types nothing here is none.
fn keyboard_key_of(code: KeyCode, shift: bool, caps: bool) -> Option<KbdKey> {
    let letter = |ch: char| KbdKey::Char(if shift ^ caps { ch.to_ascii_uppercase() } else { ch });
    let text = |plain: char, up: char| KbdKey::Char(if shift { up } else { plain });
    Some(match code {
        KeyCode::KEY_ENTER | KeyCode::KEY_KPENTER => KbdKey::Enter,
        KeyCode::KEY_BACKSPACE => KbdKey::Backspace,
        KeyCode::KEY_TAB => KbdKey::Tab,
        KeyCode::KEY_ESC => KbdKey::Escape,
        KeyCode::KEY_DELETE => KbdKey::Delete,
        KeyCode::KEY_LEFT => KbdKey::Left,
        KeyCode::KEY_RIGHT => KbdKey::Right,
        KeyCode::KEY_UP => KbdKey::Up,
        KeyCode::KEY_DOWN => KbdKey::Down,
        KeyCode::KEY_HOME => KbdKey::Home,
        KeyCode::KEY_END => KbdKey::End,
        KeyCode::KEY_PAGEUP => KbdKey::PageUp,
        KeyCode::KEY_PAGEDOWN => KbdKey::PageDown,
        KeyCode::KEY_A => letter('a'),
        KeyCode::KEY_B => letter('b'),
        KeyCode::KEY_C => letter('c'),
        KeyCode::KEY_D => letter('d'),
        KeyCode::KEY_E => letter('e'),
        KeyCode::KEY_F => letter('f'),
        KeyCode::KEY_G => letter('g'),
        KeyCode::KEY_H => letter('h'),
        KeyCode::KEY_I => letter('i'),
        KeyCode::KEY_J => letter('j'),
        KeyCode::KEY_K => letter('k'),
        KeyCode::KEY_L => letter('l'),
        KeyCode::KEY_M => letter('m'),
        KeyCode::KEY_N => letter('n'),
        KeyCode::KEY_O => letter('o'),
        KeyCode::KEY_P => letter('p'),
        KeyCode::KEY_Q => letter('q'),
        KeyCode::KEY_R => letter('r'),
        KeyCode::KEY_S => letter('s'),
        KeyCode::KEY_T => letter('t'),
        KeyCode::KEY_U => letter('u'),
        KeyCode::KEY_V => letter('v'),
        KeyCode::KEY_W => letter('w'),
        KeyCode::KEY_X => letter('x'),
        KeyCode::KEY_Y => letter('y'),
        KeyCode::KEY_Z => letter('z'),
        KeyCode::KEY_1 => text('1', '!'),
        KeyCode::KEY_2 => text('2', '@'),
        KeyCode::KEY_3 => text('3', '#'),
        KeyCode::KEY_4 => text('4', '$'),
        KeyCode::KEY_5 => text('5', '%'),
        KeyCode::KEY_6 => text('6', '^'),
        KeyCode::KEY_7 => text('7', '&'),
        KeyCode::KEY_8 => text('8', '*'),
        KeyCode::KEY_9 => text('9', '('),
        KeyCode::KEY_0 => text('0', ')'),
        KeyCode::KEY_SPACE => KbdKey::Char(' '),
        KeyCode::KEY_MINUS => text('-', '_'),
        KeyCode::KEY_EQUAL => text('=', '+'),
        KeyCode::KEY_LEFTBRACE => text('[', '{'),
        KeyCode::KEY_RIGHTBRACE => text(']', '}'),
        KeyCode::KEY_BACKSLASH => text('\\', '|'),
        KeyCode::KEY_SEMICOLON => text(';', ':'),
        KeyCode::KEY_APOSTROPHE => text('\'', '"'),
        KeyCode::KEY_GRAVE => text('`', '~'),
        KeyCode::KEY_COMMA => text(',', '<'),
        KeyCode::KEY_DOT => text('.', '>'),
        KeyCode::KEY_SLASH => text('/', '?'),
        _ => return None,
    })
}

fn key_of(code: KeyCode) -> Option<Key> {
    match code {
        KeyCode::KEY_POWER => Some(Key::Power),
        KeyCode::KEY_VOLUMEUP => Some(Key::VolumeUp),
        KeyCode::KEY_VOLUMEDOWN => Some(Key::VolumeDown),
        KeyCode::KEY_BACK => Some(Key::Back),
        _ => None,
    }
}

/// A device read failed because it was unplugged.
fn gone(e: &io::Error) -> bool {
    e.raw_os_error() == Some(libc::ENODEV)
}

/// Each slot's value of a multitouch axis. The kernel keeps multitouch
/// values per slot, apart from the axis state the ABS queries return, and
/// hands them out through EVIOCGMTSLOTS: the axis code, then one value per
/// slot.
fn slot_values(dev: &RawDevice, axis: AbsoluteAxisCode, slots: usize) -> io::Result<Vec<i32>> {
    let mut buf = vec![0i32; 1 + slots];
    buf[0] = i32::from(axis.0);
    // _IOC(_IOC_READ, 'E', 0x0a, size)
    let request = (2u32 << 30) | (((buf.len() * 4) as u32) << 16) | (u32::from(b'E') << 8) | 0x0a;
    if unsafe { libc::ioctl(dev.as_raw_fd(), request as _, buf.as_mut_ptr()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(buf.split_off(1))
}

/// The direct-touch panel: every finger it follows, each in a slot of its
/// own (multitouch protocol B).
struct Panel {
    dev: RawDevice,
    path: PathBuf,
    x_range: (i32, i32),
    y_range: (i32, i32),
    slots: Slots,
    /// The kernel dropped events that were not read in time; what arrives
    /// up to the next report is incomplete.
    dropped: bool,
}

impl Panel {
    fn new(path: PathBuf, dev: RawDevice) -> Result<Self> {
        let mut x_range = None;
        let mut y_range = None;
        let mut slots = 1;
        for (axis, info) in dev.get_absinfo().context("read touch axis ranges")? {
            match axis {
                AbsoluteAxisCode::ABS_MT_POSITION_X => x_range = Some((info.minimum(), info.maximum())),
                AbsoluteAxisCode::ABS_MT_POSITION_Y => y_range = Some((info.minimum(), info.maximum())),
                AbsoluteAxisCode::ABS_MT_SLOT => slots = info.maximum() as usize + 1,
                _ => {}
            }
        }
        let x_range = x_range.ok_or_else(|| anyhow!("touch panel reports no X range"))?;
        let y_range = y_range.ok_or_else(|| anyhow!("touch panel reports no Y range"))?;
        // Stamp events with the clock the UI keeps time by: how fast a
        // finger moved when it lifted is measured from these stamps.
        // EVIOCSCLOCKID: _IOW('E', 0xa0, int)
        let request = (1u32 << 30) | (4u32 << 16) | (u32::from(b'E') << 8) | 0xa0;
        let clock: libc::c_int = libc::CLOCK_MONOTONIC;
        if unsafe { libc::ioctl(dev.as_raw_fd(), request as _, &clock) } < 0 {
            return Err(io::Error::last_os_error()).context("stamp touch events with the monotonic clock");
        }
        set_nonblocking(dev.as_raw_fd()).context("make touch non-blocking")?;
        let mut panel = Panel { dev, path, x_range, y_range, slots: Slots::new(slots), dropped: false };
        // The kernel drops a position equal to the one a slot already holds,
        // so a touch landing where the last one lifted carries no position;
        // start from what the panel holds now.
        panel.resync().context("read the touch state")?;
        eprintln!("touch {:?}: x {:?} y {:?}, {slots} slots, slot 0 at {:?}", panel.dev.name().unwrap_or("?"), x_range, y_range, panel.slots.at(0));
        Ok(panel)
    }

    /// Read the current slot and every slot's finger back from the panel.
    fn resync(&mut self) -> io::Result<()> {
        let count = self.slots.count();
        let current = self.dev.get_abs_state()?[usize::from(AbsoluteAxisCode::ABS_MT_SLOT.0)].value as usize;
        let contacts = slot_values(&self.dev, AbsoluteAxisCode::ABS_MT_TRACKING_ID, count)?;
        let xs = slot_values(&self.dev, AbsoluteAxisCode::ABS_MT_POSITION_X, count)?;
        let ys = slot_values(&self.dev, AbsoluteAxisCode::ABS_MT_POSITION_Y, count)?;
        self.slots.restore(current, &contacts, &xs, &ys);
        Ok(())
    }

    fn read(&mut self, w: f32, h: f32, rotation: u16, out: &mut Vec<Event>) -> io::Result<()> {
        let events: Vec<InputEvent> = match self.dev.fetch_events() {
            Ok(events) => events.collect(),
            Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(()),
            Err(e) => return Err(e),
        };
        for e in events {
            match e.destructure() {
                // Skip to the next report and read the state back there.
                EventSummary::Synchronization(_, SynchronizationCode::SYN_DROPPED, _) => self.dropped = true,
                EventSummary::Synchronization(_, SynchronizationCode::SYN_REPORT, _) => {
                    if std::mem::take(&mut self.dropped) {
                        self.resync()?;
                    }
                    let time = e.as_ref().time;
                    let at = time.tv_sec as u64 * 1000 + time.tv_usec as u64 / 1000;
                    let (x_range, y_range) = (self.x_range, self.y_range);
                    let place = |x, y| coordinates::map((x, y), x_range, y_range, w, h, rotation);
                    out.extend(self.slots.report(place).into_iter().map(|touch| Event::Touch(touch, at)));
                }
                _ if self.dropped => {}
                EventSummary::AbsoluteAxis(_, AbsoluteAxisCode::ABS_MT_SLOT, v) => self.slots.select(v as usize),
                EventSummary::AbsoluteAxis(_, AbsoluteAxisCode::ABS_MT_TRACKING_ID, v) => self.slots.contact(v),
                EventSummary::AbsoluteAxis(_, AbsoluteAxisCode::ABS_MT_POSITION_X, v) => self.slots.x(v),
                EventSummary::AbsoluteAxis(_, AbsoluteAxisCode::ABS_MT_POSITION_Y, v) => self.slots.y(v),
                _ => {}
            }
        }
        Ok(())
    }
}

/// The touchscreen and the hardware buttons. /dev/input is watched, so a
/// device that shows up later, such as a touch panel whose driver module
/// loads after the UI starts, is picked up when it appears.
pub struct Inputs {
    watch: OwnedFd,
    /// The watch and every device taken in: a touch or a key press keeps
    /// the phone awake until it is read.
    wakeful: Wakeful,
    panel: Option<Panel>,
    buttons: Vec<(PathBuf, RawDevice)>,
    keyboards: Vec<(PathBuf, RawDevice)>,
    /// Modifiers a keyboard plugged in holds, and whether Caps Lock is on.
    shift: bool,
    ctrl: bool,
    caps: bool,
    seen: HashSet<PathBuf>,
    /// What the touchscreen is told each time its panel is taken in.
    touch_writes: Vec<Write>,
    /// Part of the name of the device the touches come in on, where the
    /// kernel's own direct-touch device is not the one that reports them.
    touch_device: Option<String>,
    /// Clockwise rotation from the sensor's axes to the display's, as the
    /// device description gives it.
    rotation: u16,
    w: f32,
    h: f32,
}

impl Inputs {
    pub fn open(w: u32, h: u32, touch_writes: Vec<Write>, touch_device: Option<String>, rotation: u16) -> Result<Self> {
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error()).context("create inotify instance");
        }
        let watch = unsafe { OwnedFd::from_raw_fd(fd) };
        let dir = CString::new("/dev/input")?;
        // IN_ATTRIB too: ueventd sets a node's owner and mode right after
        // creating it, and the node may only open once that is done.
        if unsafe { libc::inotify_add_watch(fd, dir.as_ptr(), libc::IN_CREATE | libc::IN_ATTRIB) } < 0 {
            return Err(io::Error::last_os_error()).context("watch /dev/input");
        }
        let wakeful = Wakeful::new()?;
        wakeful.add(fd)?;
        let mut inputs = Inputs {
            watch,
            wakeful,
            panel: None,
            buttons: Vec::new(),
            keyboards: Vec::new(),
            shift: false,
            ctrl: false,
            caps: false,
            seen: HashSet::new(),
            touch_writes,
            touch_device,
            rotation,
            w: w as f32,
            h: h as f32,
        };
        inputs.scan()?;
        if inputs.panel.is_none() {
            eprintln!("no touch panel yet; waiting for one to appear under /dev/input");
        }
        Ok(inputs)
    }

    /// Take in the devices under /dev/input not seen before: the first
    /// direct multitouch device as the panel, and every device with a
    /// power, volume or back key as buttons. A panel taken in is told what
    /// the device description writes to the touchscreen.
    fn scan(&mut self) -> Result<()> {
        for (path, dev) in evdev::raw_stream::enumerate() {
            if !self.seen.insert(path.clone()) {
                continue;
            }
            let direct = dev.properties().contains(PropType::DIRECT);
            // A touchpad that calls itself a touch (the docked keyboard's)
            // is a pointer, not the panel: only a device that is not one is
            // taken by name.
            let pointer = dev.properties().contains(PropType::POINTER);
            let named = !pointer && self.touch_device.as_deref().is_some_and(|name| dev.name().unwrap_or("").contains(name));
            let mt = dev
                .supported_absolute_axes()
                .is_some_and(|a| a.contains(AbsoluteAxisCode::ABS_MT_POSITION_X) && a.contains(AbsoluteAxisCode::ABS_MT_POSITION_Y));
            let keys = dev.supported_keys().is_some_and(|k| KEYS.iter().any(|c| k.contains(*c)));
            // A keyboard of its own types letters: the device a docked or
            // plugged-in keyboard comes in on.
            let typing = dev
                .supported_keys()
                .is_some_and(|k| k.contains(KeyCode::KEY_A) && k.contains(KeyCode::KEY_Z) && k.contains(KeyCode::KEY_ENTER));
            eprintln!("input {}: {:?} direct={direct} named={named} multitouch={mt} keys={keys} keyboard={typing}", path.display(), dev.name().unwrap_or("?"));
            if (direct || named) && mt && self.panel.is_none() {
                self.wakeful.add(dev.as_raw_fd())?;
                self.panel = Some(Panel::new(path, dev)?);
                self.configure_touch()?;
            } else if typing {
                set_nonblocking(dev.as_raw_fd()).context("make keyboard non-blocking")?;
                self.wakeful.add(dev.as_raw_fd())?;
                self.keyboards.push((path, dev));
            } else if keys {
                set_nonblocking(dev.as_raw_fd()).context("make buttons non-blocking")?;
                self.wakeful.add(dev.as_raw_fd())?;
                self.buttons.push((path, dev));
            }
        }
        Ok(())
    }

    pub fn configure_touch(&self) -> Result<()> {
        for w in &self.touch_writes {
            fs::write(&w.path, &w.value).with_context(|| format!("write {} to {}", w.value, w.path))?;
            skyward_sys::kmsg(&format!("wrote {} to {} for the touchscreen", w.value, w.path))?;
        }
        Ok(())
    }

    /// Empty the watch's queue; true when /dev/input changed.
    fn changed(&self) -> Result<bool> {
        let mut buf = [0u8; 4096];
        let mut any = false;
        loop {
            let n = unsafe { libc::read(self.watch.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if n >= 0 {
                any = true;
                continue;
            }
            let err = io::Error::last_os_error();
            match err.kind() {
                ErrorKind::WouldBlock => return Ok(any),
                ErrorKind::Interrupted => continue,
                _ => return Err(err).context("read /dev/input changes"),
            }
        }
    }

    /// Whether a touch panel has come up.
    pub fn has_panel(&self) -> bool {
        self.panel.is_some()
    }

    /// Readable while a device has something queued, or /dev/input changed.
    pub fn fd(&self) -> RawFd {
        self.wakeful.fd()
    }

    /// Everything the devices have queued, as touches and key presses.
    pub fn read(&mut self) -> Result<Vec<Event>> {
        if self.changed()? {
            self.scan()?;
        }
        let mut out = Vec::new();
        if let Some(panel) = &mut self.panel {
            match panel.read(self.w, self.h, self.rotation, &mut out) {
                Ok(()) => {}
                Err(e) if gone(&e) => {
                    eprintln!("input {}: removed", panel.path.display());
                    // The fingers it followed lift with it.
                    let at = monotonic_ms();
                    out.extend(panel.slots.lift_all().into_iter().map(|touch| Event::Touch(touch, at)));
                    self.seen.remove(&panel.path);
                    self.panel = None;
                }
                Err(e) => return Err(e).context("read touch events"),
            }
        }
        let mut removed = Vec::new();
        for (i, (path, b)) in self.buttons.iter_mut().enumerate() {
            match b.fetch_events() {
                Ok(events) => {
                    // The kernel's own repeats of a key held are left out;
                    // the UI times its own.
                    for e in events {
                        if let EventSummary::Key(_, code, value @ (0 | 1)) = e.destructure()
                            && let Some(k) = key_of(code)
                        {
                            out.push(Event::Key(k, value == 1));
                        }
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(e) if gone(&e) => {
                    eprintln!("input {}: removed", path.display());
                    removed.push(i);
                }
                Err(e) => return Err(e).context("read button events"),
            }
        }
        for i in removed.into_iter().rev() {
            let (path, _) = self.buttons.remove(i);
            self.seen.remove(&path);
        }
        let (mut shift, mut ctrl, mut caps) = (self.shift, self.ctrl, self.caps);
        let mut removed_kb = Vec::new();
        for (i, (path, kb)) in self.keyboards.iter_mut().enumerate() {
            match kb.fetch_events() {
                Ok(events) => {
                    for e in events {
                        if let EventSummary::Key(_, code, value) = e.destructure() {
                            match code {
                                KeyCode::KEY_LEFTSHIFT | KeyCode::KEY_RIGHTSHIFT => shift = value != 0,
                                KeyCode::KEY_LEFTCTRL | KeyCode::KEY_RIGHTCTRL => ctrl = value != 0,
                                KeyCode::KEY_CAPSLOCK => {
                                    if value == 1 {
                                        caps = !caps;
                                    }
                                }
                                // A held key repeats as the kernel says, where
                                // the key types letters or moves the cursor.
                                _ if value == 1 || value == 2 => {
                                    if let Some(k) = keyboard_key_of(code, shift, caps) {
                                        out.push(Event::Keyboard(k, ctrl));
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(e) if gone(&e) => {
                    eprintln!("input {}: keyboard removed", path.display());
                    removed_kb.push(i);
                }
                Err(e) => return Err(e).context("read keyboard events"),
            }
        }
        self.shift = shift;
        self.ctrl = ctrl;
        self.caps = caps;
        for i in removed_kb.into_iter().rev() {
            let (path, _) = self.keyboards.remove(i);
            self.seen.remove(&path);
        }
        Ok(out)
    }
}
