use crossterm::event::Event;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppEvent {
    Crossterm(Event),
    MouseBack,
    MouseForward,
}

#[cfg(unix)]
mod platform {
    use std::collections::VecDeque;
    use std::fs::File;
    use std::io;
    use std::os::unix::io::{AsRawFd, RawFd};
    use std::time::{Duration, Instant};

    use crossterm::event::{
        Event, KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers, MediaKeyCode,
        ModifierKeyCode, MouseButton, MouseEvent, MouseEventKind,
    };

    use super::AppEvent;

    const MAX_CSI_LEN: usize = 64;
    const ESC_TIMEOUT_MS: u64 = 15;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) enum ParseStep {
        Event(AppEvent, usize),
        Ignore(usize),
        Incomplete,
    }

    pub struct InputReader {
        fd: RawFd,
        _tty_file: Option<File>,
        buf: Vec<u8>,
        queue: VecDeque<AppEvent>,
        last_size: (u16, u16),
    }

    impl InputReader {
        pub fn new() -> io::Result<Self> {
            let (fd, tty_file) = if unsafe { libc::isatty(libc::STDIN_FILENO) } == 1 {
                (libc::STDIN_FILENO, None)
            } else {
                let file = File::options().read(true).write(true).open("/dev/tty")?;
                let raw = file.as_raw_fd();
                (raw, Some(file))
            };
            let last_size = crossterm::terminal::size().unwrap_or((80, 24));
            Ok(Self {
                fd,
                _tty_file: tty_file,
                buf: Vec::with_capacity(1024),
                queue: VecDeque::new(),
                last_size,
            })
        }

        pub fn poll_event(&mut self, timeout: Duration) -> io::Result<Option<AppEvent>> {
            if let Ok(size) = crossterm::terminal::size()
                && size != self.last_size
            {
                self.last_size = size;
                return Ok(Some(AppEvent::Crossterm(Event::Resize(size.0, size.1))));
            }

            if let Some(ev) = self.queue.pop_front() {
                return Ok(Some(ev));
            }

            let deadline = Instant::now() + timeout;

            loop {
                self.drain_buffer(false);
                if let Some(ev) = self.queue.pop_front() {
                    return Ok(Some(ev));
                }

                let wait = if self.buf == *b"\x1B" {
                    let esc_wait = Duration::from_millis(ESC_TIMEOUT_MS);
                    let remaining = deadline.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        esc_wait
                    } else {
                        remaining.min(esc_wait)
                    }
                } else {
                    deadline.saturating_duration_since(Instant::now())
                };

                let ready = poll_fd_readable(self.fd, wait)?;
                if ready {
                    let mut tmp = [0u8; 1024];
                    match read_fd(self.fd, &mut tmp) {
                        Ok(0) => return Ok(None),
                        Ok(n) => {
                            self.buf.extend_from_slice(&tmp[..n]);
                            let more = poll_fd_readable(self.fd, Duration::ZERO).unwrap_or(false);
                            self.drain_buffer(more);
                            if let Some(ev) = self.queue.pop_front() {
                                return Ok(Some(ev));
                            }
                        }
                        Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => {}
                        Err(err) => return Err(err),
                    }
                } else if self.buf == *b"\x1B" {
                    self.buf.clear();
                    return Ok(Some(AppEvent::Crossterm(Event::Key(KeyCode::Esc.into()))));
                } else if Instant::now() >= deadline {
                    return Ok(None);
                }
            }
        }

        fn drain_buffer(&mut self, input_available: bool) {
            while !self.buf.is_empty() {
                let more = input_available || self.buf.len() > 1;
                match parse_next_event(&self.buf, more) {
                    ParseStep::Event(ev, consumed) => {
                        self.buf.drain(..consumed);
                        self.queue.push_back(ev);
                    }
                    ParseStep::Ignore(consumed) => {
                        self.buf.drain(..consumed);
                    }
                    ParseStep::Incomplete => break,
                }
            }
        }
    }

    fn poll_fd_readable(fd: RawFd, timeout: Duration) -> io::Result<bool> {
        let mut pfd = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let timeout_ms = timeout.as_millis().min(i32::MAX as u128) as i32;
        loop {
            let ret = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
            if ret < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(err);
            }
            return Ok(ret > 0 && (pfd.revents & (libc::POLLIN | libc::POLLHUP)) != 0);
        }
    }

    fn read_fd(fd: RawFd, out: &mut [u8]) -> io::Result<usize> {
        let ret = unsafe { libc::read(fd, out.as_mut_ptr().cast::<libc::c_void>(), out.len()) };
        if ret < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(ret as usize)
        }
    }

    pub(crate) fn parse_next_event(buf: &[u8], input_available: bool) -> ParseStep {
        if buf.is_empty() {
            return ParseStep::Incomplete;
        }

        match buf[0] {
            b'\x1B' => {
                if buf.len() == 1 {
                    if input_available {
                        ParseStep::Incomplete
                    } else {
                        ParseStep::Event(AppEvent::Crossterm(Event::Key(KeyCode::Esc.into())), 1)
                    }
                } else {
                    match buf[1] {
                        b'O' => parse_ss3(buf),
                        b'[' => parse_csi(buf),
                        b'\x1B' => ParseStep::Event(
                            AppEvent::Crossterm(Event::Key(KeyCode::Esc.into())),
                            2,
                        ),
                        _ => match parse_next_event(&buf[1..], input_available) {
                            ParseStep::Event(AppEvent::Crossterm(Event::Key(mut key)), n) => {
                                key.modifiers |= KeyModifiers::ALT;
                                ParseStep::Event(AppEvent::Crossterm(Event::Key(key)), n + 1)
                            }
                            ParseStep::Event(ev, n) => ParseStep::Event(ev, n + 1),
                            ParseStep::Ignore(n) => ParseStep::Ignore(n + 1),
                            ParseStep::Incomplete => ParseStep::Incomplete,
                        },
                    }
                }
            }
            b'\r' => ParseStep::Event(AppEvent::Crossterm(Event::Key(KeyCode::Enter.into())), 1),
            b'\t' => ParseStep::Event(AppEvent::Crossterm(Event::Key(KeyCode::Tab.into())), 1),
            b'\x7F' => ParseStep::Event(
                AppEvent::Crossterm(Event::Key(KeyCode::Backspace.into())),
                1,
            ),
            c @ b'\x01'..=b'\x1A' => ParseStep::Event(
                AppEvent::Crossterm(Event::Key(KeyEvent::new(
                    KeyCode::Char((c - 0x01 + b'a') as char),
                    KeyModifiers::CONTROL,
                ))),
                1,
            ),
            c @ b'\x1C'..=b'\x1F' => ParseStep::Event(
                AppEvent::Crossterm(Event::Key(KeyEvent::new(
                    KeyCode::Char((c - 0x1C + b'4') as char),
                    KeyModifiers::CONTROL,
                ))),
                1,
            ),
            b'\0' => ParseStep::Event(
                AppEvent::Crossterm(Event::Key(KeyEvent::new(
                    KeyCode::Char(' '),
                    KeyModifiers::CONTROL,
                ))),
                1,
            ),
            _ => parse_utf8_char(buf),
        }
    }

    fn parse_utf8_char(buf: &[u8]) -> ParseStep {
        let first = buf[0];
        let needed = if first & 0x80 == 0 {
            1
        } else if first & 0xE0 == 0xC0 {
            2
        } else if first & 0xF0 == 0xE0 {
            3
        } else if first & 0xF8 == 0xF0 {
            4
        } else {
            return ParseStep::Ignore(1);
        };

        if buf.len() < needed {
            return ParseStep::Incomplete;
        }

        match std::str::from_utf8(&buf[..needed]) {
            Ok(s) => {
                if let Some(ch) = s.chars().next() {
                    let modifiers = if ch.is_uppercase() {
                        KeyModifiers::SHIFT
                    } else {
                        KeyModifiers::NONE
                    };
                    ParseStep::Event(
                        AppEvent::Crossterm(Event::Key(KeyEvent::new(
                            KeyCode::Char(ch),
                            modifiers,
                        ))),
                        needed,
                    )
                } else {
                    ParseStep::Ignore(needed)
                }
            }
            Err(_) => ParseStep::Ignore(1),
        }
    }

    fn parse_ss3(buf: &[u8]) -> ParseStep {
        if buf.len() < 3 {
            return ParseStep::Incomplete;
        }
        let code = match buf[2] {
            b'A' => KeyCode::Up,
            b'B' => KeyCode::Down,
            b'C' => KeyCode::Right,
            b'D' => KeyCode::Left,
            b'H' => KeyCode::Home,
            b'F' => KeyCode::End,
            v @ b'P'..=b'S' => KeyCode::F(1 + v - b'P'),
            _ => return ParseStep::Ignore(3),
        };
        ParseStep::Event(AppEvent::Crossterm(Event::Key(code.into())), 3)
    }

    fn parse_csi(buf: &[u8]) -> ParseStep {
        if buf.len() < 3 {
            return ParseStep::Incomplete;
        }

        // Bracketed paste can be arbitrarily long, so handle it before MAX_CSI_LEN.
        if buf.starts_with(b"\x1B[200~") {
            let end_marker = b"\x1B[201~";
            return if let Some(pos) = buf[6..]
                .windows(end_marker.len())
                .position(|w| w == end_marker)
            {
                let text = String::from_utf8_lossy(&buf[6..6 + pos]).into_owned();
                let consumed = 6 + pos + end_marker.len();
                ParseStep::Event(AppEvent::Crossterm(Event::Paste(text)), consumed)
            } else {
                ParseStep::Incomplete
            };
        }

        // Potential prefix of bracketed paste start `\x1B[200~`.
        if buf.len() < 6 && b"\x1B[200~".starts_with(buf) {
            return ParseStep::Incomplete;
        }

        // X10/normal mouse encoding: ESC [ M cb cx cy (6 bytes).
        if buf[2] == b'M' {
            if buf.len() < 6 {
                return ParseStep::Incomplete;
            }
            let cb = buf[3].saturating_sub(32);
            let cx = u16::from(buf[4].saturating_sub(32)).saturating_sub(1);
            let cy = u16::from(buf[5].saturating_sub(32)).saturating_sub(1);
            return decode_mouse_event(cb, cx, cy, false, 6);
        }

        // Find the CSI final byte (0x40..=0x7E).
        let Some(rel_end) = buf[2..].iter().position(|&b| (0x40..=0x7E).contains(&b)) else {
            return if buf.len() > MAX_CSI_LEN {
                ParseStep::Ignore(buf.len())
            } else {
                ParseStep::Incomplete
            };
        };

        let end = 2 + rel_end;
        let len = end + 1;
        let final_byte = buf[end];
        let params = &buf[2..end];

        if params.starts_with(b"<") && matches!(final_byte, b'M' | b'm') {
            return parse_sgr_mouse(&params[1..], final_byte == b'm', len);
        }

        if final_byte == b'M' {
            return parse_rxvt_mouse(params, len);
        }

        if final_byte == b'u' {
            return parse_kitty_csi_u(params, len);
        }

        if final_byte == b'~' {
            return parse_csi_tilde(params, len);
        }

        // Ignore cursor position reports (`CSI row;col R`) and device attributes (`CSI ? ... c`).
        if final_byte == b'R' && params.contains(&b';') {
            return ParseStep::Ignore(len);
        }
        if final_byte == b'c' && params.starts_with(b"?") {
            return ParseStep::Ignore(len);
        }

        match final_byte {
            b'I' => ParseStep::Event(AppEvent::Crossterm(Event::FocusGained), len),
            b'O' => ParseStep::Event(AppEvent::Crossterm(Event::FocusLost), len),
            b'Z' => {
                let (mut modifiers, kind, state) = parse_csi_modifier_params(params);
                modifiers |= KeyModifiers::SHIFT;
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Key(KeyEvent::new_with_kind_and_state(
                        KeyCode::BackTab,
                        modifiers,
                        kind,
                        state,
                    ))),
                    len,
                )
            }
            b'A' | b'B' | b'C' | b'D' | b'F' | b'H' | b'P' | b'Q' | b'R' | b'S' => {
                let (modifiers, kind, state) = parse_csi_modifier_params(params);
                let code = match final_byte {
                    b'A' => KeyCode::Up,
                    b'B' => KeyCode::Down,
                    b'C' => KeyCode::Right,
                    b'D' => KeyCode::Left,
                    b'F' => KeyCode::End,
                    b'H' => KeyCode::Home,
                    b'P' => KeyCode::F(1),
                    b'Q' => KeyCode::F(2),
                    b'R' => KeyCode::F(3),
                    b'S' => KeyCode::F(4),
                    _ => return ParseStep::Ignore(len),
                };
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Key(KeyEvent::new_with_kind_and_state(
                        code, modifiers, kind, state,
                    ))),
                    len,
                )
            }
            _ => ParseStep::Ignore(len),
        }
    }

    fn parse_sgr_mouse(params: &[u8], is_release: bool, len: usize) -> ParseStep {
        let Ok(s) = std::str::from_utf8(params) else {
            return ParseStep::Ignore(len);
        };
        let mut parts = s.split(';');
        let (Some(cb_s), Some(cx_s), Some(cy_s)) = (parts.next(), parts.next(), parts.next())
        else {
            return ParseStep::Ignore(len);
        };
        let (Ok(cb), Ok(cx_raw), Ok(cy_raw)) =
            (cb_s.parse::<u8>(), cx_s.parse::<u16>(), cy_s.parse::<u16>())
        else {
            return ParseStep::Ignore(len);
        };
        let cx = cx_raw.saturating_sub(1);
        let cy = cy_raw.saturating_sub(1);
        decode_mouse_event(cb, cx, cy, is_release, len)
    }

    fn parse_rxvt_mouse(params: &[u8], len: usize) -> ParseStep {
        let Ok(s) = std::str::from_utf8(params) else {
            return ParseStep::Ignore(len);
        };
        let mut parts = s.split(';');
        let (Some(cb_s), Some(cx_s), Some(cy_s)) = (parts.next(), parts.next(), parts.next())
        else {
            return ParseStep::Ignore(len);
        };
        let (Ok(cb_raw), Ok(cx_raw), Ok(cy_raw)) =
            (cb_s.parse::<u8>(), cx_s.parse::<u16>(), cy_s.parse::<u16>())
        else {
            return ParseStep::Ignore(len);
        };
        let cb = cb_raw.saturating_sub(32);
        let cx = cx_raw.saturating_sub(1);
        let cy = cy_raw.saturating_sub(1);
        decode_mouse_event(cb, cx, cy, false, len)
    }

    fn decode_mouse_event(
        cb: u8,
        column: u16,
        row: u16,
        is_release: bool,
        len: usize,
    ) -> ParseStep {
        let button_number = (cb & 0b0000_0011) | ((cb & 0b1100_0000) >> 4);
        let dragging = (cb & 0b0010_0000) != 0;

        if button_number == 8 {
            return if !is_release && !dragging {
                ParseStep::Event(AppEvent::MouseBack, len)
            } else {
                ParseStep::Ignore(len)
            };
        }
        if button_number == 9 {
            return if !is_release && !dragging {
                ParseStep::Event(AppEvent::MouseForward, len)
            } else {
                ParseStep::Ignore(len)
            };
        }

        let mut kind = match (button_number, dragging) {
            (0, false) => MouseEventKind::Down(MouseButton::Left),
            (1, false) => MouseEventKind::Down(MouseButton::Middle),
            (2, false) => MouseEventKind::Down(MouseButton::Right),
            (0, true) => MouseEventKind::Drag(MouseButton::Left),
            (1, true) => MouseEventKind::Drag(MouseButton::Middle),
            (2, true) => MouseEventKind::Drag(MouseButton::Right),
            (3, false) => MouseEventKind::Up(MouseButton::Left),
            (3, true) | (4, true) | (5, true) => MouseEventKind::Moved,
            (4, false) => MouseEventKind::ScrollUp,
            (5, false) => MouseEventKind::ScrollDown,
            (6, false) => MouseEventKind::ScrollLeft,
            (7, false) => MouseEventKind::ScrollRight,
            _ => return ParseStep::Ignore(len),
        };

        if is_release && let MouseEventKind::Down(btn) = kind {
            kind = MouseEventKind::Up(btn);
        }

        let mut modifiers = KeyModifiers::empty();
        if (cb & 0b0000_0100) != 0 {
            modifiers |= KeyModifiers::SHIFT;
        }
        if (cb & 0b0000_1000) != 0 {
            modifiers |= KeyModifiers::ALT;
        }
        if (cb & 0b0001_0000) != 0 {
            modifiers |= KeyModifiers::CONTROL;
        }

        ParseStep::Event(
            AppEvent::Crossterm(Event::Mouse(MouseEvent {
                kind,
                column,
                row,
                modifiers,
            })),
            len,
        )
    }

    fn parse_csi_tilde(params: &[u8], len: usize) -> ParseStep {
        let Ok(s) = std::str::from_utf8(params) else {
            return ParseStep::Ignore(len);
        };
        let mut split = s.split(';');
        let Some(first) = split.next().and_then(|v| v.parse::<u8>().ok()) else {
            return ParseStep::Ignore(len);
        };
        let (modifiers, kind, state) = parse_mod_and_kind(split.next());
        if first == 27 {
            let Some(cp) = split.next().and_then(|v| v.parse::<u32>().ok()) else {
                return ParseStep::Ignore(len);
            };
            let code = match cp {
                13 => KeyCode::Enter,
                27 => KeyCode::Esc,
                127 => KeyCode::Backspace,
                9 => {
                    if modifiers.contains(KeyModifiers::SHIFT) {
                        KeyCode::BackTab
                    } else {
                        KeyCode::Tab
                    }
                }
                _ => match char::from_u32(cp) {
                    Some(c) => KeyCode::Char(c),
                    None => return ParseStep::Ignore(len),
                },
            };
            return ParseStep::Event(
                AppEvent::Crossterm(Event::Key(KeyEvent::new_with_kind_and_state(
                    code, modifiers, kind, state,
                ))),
                len,
            );
        }
        let code = match first {
            1 | 7 => KeyCode::Home,
            2 => KeyCode::Insert,
            3 => KeyCode::Delete,
            4 | 8 => KeyCode::End,
            5 => KeyCode::PageUp,
            6 => KeyCode::PageDown,
            v @ 11..=15 => KeyCode::F(v - 10),
            v @ 17..=21 => KeyCode::F(v - 11),
            v @ 23..=26 => KeyCode::F(v - 12),
            v @ 28..=29 => KeyCode::F(v - 15),
            v @ 31..=34 => KeyCode::F(v - 17),
            _ => return ParseStep::Ignore(len),
        };
        ParseStep::Event(
            AppEvent::Crossterm(Event::Key(KeyEvent::new_with_kind_and_state(
                code, modifiers, kind, state,
            ))),
            len,
        )
    }

    fn parse_kitty_csi_u(params: &[u8], len: usize) -> ParseStep {
        if params.starts_with(b"?") {
            return ParseStep::Ignore(len);
        }
        let Ok(s) = std::str::from_utf8(params) else {
            return ParseStep::Ignore(len);
        };
        let mut split = s.split(';');
        let Some(code_part) = split.next() else {
            return ParseStep::Ignore(len);
        };
        let mut codepoints = code_part.split(':');
        let Some(codepoint) = codepoints.next().and_then(|v| v.parse::<u32>().ok()) else {
            return ParseStep::Ignore(len);
        };

        let (mut modifiers, kind, state_from_mod) = parse_mod_and_kind(split.next());

        let (mut keycode, state_from_key) =
            if let Some((code, state)) = translate_functional_key_code(codepoint) {
                (code, state)
            } else if let Some(c) = char::from_u32(codepoint) {
                let code = match c {
                    '\x1B' => KeyCode::Esc,
                    '\r' => KeyCode::Enter,
                    '\t' => {
                        if modifiers.contains(KeyModifiers::SHIFT) {
                            KeyCode::BackTab
                        } else {
                            KeyCode::Tab
                        }
                    }
                    '\x7F' => KeyCode::Backspace,
                    _ => KeyCode::Char(c),
                };
                (code, KeyEventState::empty())
            } else {
                return ParseStep::Ignore(len);
            };

        if let KeyCode::Modifier(m) = keycode {
            match m {
                ModifierKeyCode::LeftAlt | ModifierKeyCode::RightAlt => {
                    modifiers |= KeyModifiers::ALT;
                }
                ModifierKeyCode::LeftControl | ModifierKeyCode::RightControl => {
                    modifiers |= KeyModifiers::CONTROL;
                }
                ModifierKeyCode::LeftShift | ModifierKeyCode::RightShift => {
                    modifiers |= KeyModifiers::SHIFT;
                }
                ModifierKeyCode::LeftSuper | ModifierKeyCode::RightSuper => {
                    modifiers |= KeyModifiers::SUPER;
                }
                ModifierKeyCode::LeftHyper | ModifierKeyCode::RightHyper => {
                    modifiers |= KeyModifiers::HYPER;
                }
                ModifierKeyCode::LeftMeta | ModifierKeyCode::RightMeta => {
                    modifiers |= KeyModifiers::META;
                }
                _ => {}
            }
        }

        if modifiers.contains(KeyModifiers::SHIFT)
            && let Some(shifted_c) = codepoints
                .next()
                .and_then(|v| v.parse::<u32>().ok())
                .and_then(char::from_u32)
        {
            keycode = KeyCode::Char(shifted_c);
            modifiers.set(KeyModifiers::SHIFT, false);
        }

        ParseStep::Event(
            AppEvent::Crossterm(Event::Key(KeyEvent::new_with_kind_and_state(
                keycode,
                modifiers,
                kind,
                state_from_key | state_from_mod,
            ))),
            len,
        )
    }

    fn parse_csi_modifier_params(params: &[u8]) -> (KeyModifiers, KeyEventKind, KeyEventState) {
        let Ok(s) = std::str::from_utf8(params) else {
            return (KeyModifiers::NONE, KeyEventKind::Press, KeyEventState::NONE);
        };
        let mut split = s.split(';');
        let _ = split.next();
        parse_mod_and_kind(split.next())
    }

    fn parse_mod_and_kind(field: Option<&str>) -> (KeyModifiers, KeyEventKind, KeyEventState) {
        let Some(field) = field else {
            return (KeyModifiers::NONE, KeyEventKind::Press, KeyEventState::NONE);
        };
        let mut parts = field.split(':');
        let Some(mask) = parts.next().and_then(|v| v.parse::<u8>().ok()) else {
            return (KeyModifiers::NONE, KeyEventKind::Press, KeyEventState::NONE);
        };
        let kind_code = parts.next().and_then(|v| v.parse::<u8>().ok()).unwrap_or(1);
        (
            decode_modifiers(mask),
            decode_key_event_kind(kind_code),
            decode_modifiers_to_state(mask),
        )
    }

    fn decode_modifiers(mask: u8) -> KeyModifiers {
        let m = mask.saturating_sub(1);
        let mut mods = KeyModifiers::empty();
        if m & 1 != 0 {
            mods |= KeyModifiers::SHIFT;
        }
        if m & 2 != 0 {
            mods |= KeyModifiers::ALT;
        }
        if m & 4 != 0 {
            mods |= KeyModifiers::CONTROL;
        }
        if m & 8 != 0 {
            mods |= KeyModifiers::SUPER;
        }
        if m & 16 != 0 {
            mods |= KeyModifiers::HYPER;
        }
        if m & 32 != 0 {
            mods |= KeyModifiers::META;
        }
        mods
    }

    fn decode_modifiers_to_state(mask: u8) -> KeyEventState {
        let m = mask.saturating_sub(1);
        let mut state = KeyEventState::empty();
        if m & 64 != 0 {
            state |= KeyEventState::CAPS_LOCK;
        }
        if m & 128 != 0 {
            state |= KeyEventState::NUM_LOCK;
        }
        state
    }

    fn decode_key_event_kind(kind: u8) -> KeyEventKind {
        match kind {
            2 => KeyEventKind::Repeat,
            3 => KeyEventKind::Release,
            _ => KeyEventKind::Press,
        }
    }

    fn translate_functional_key_code(codepoint: u32) -> Option<(KeyCode, KeyEventState)> {
        let keycode = match codepoint {
            57399 => return Some((KeyCode::Char('0'), KeyEventState::KEYPAD)),
            57400 => return Some((KeyCode::Char('1'), KeyEventState::KEYPAD)),
            57401 => return Some((KeyCode::Char('2'), KeyEventState::KEYPAD)),
            57402 => return Some((KeyCode::Char('3'), KeyEventState::KEYPAD)),
            57403 => return Some((KeyCode::Char('4'), KeyEventState::KEYPAD)),
            57404 => return Some((KeyCode::Char('5'), KeyEventState::KEYPAD)),
            57405 => return Some((KeyCode::Char('6'), KeyEventState::KEYPAD)),
            57406 => return Some((KeyCode::Char('7'), KeyEventState::KEYPAD)),
            57407 => return Some((KeyCode::Char('8'), KeyEventState::KEYPAD)),
            57408 => return Some((KeyCode::Char('9'), KeyEventState::KEYPAD)),
            57409 => return Some((KeyCode::Char('.'), KeyEventState::KEYPAD)),
            57410 => return Some((KeyCode::Char('/'), KeyEventState::KEYPAD)),
            57411 => return Some((KeyCode::Char('*'), KeyEventState::KEYPAD)),
            57412 => return Some((KeyCode::Char('-'), KeyEventState::KEYPAD)),
            57413 => return Some((KeyCode::Char('+'), KeyEventState::KEYPAD)),
            57414 => return Some((KeyCode::Enter, KeyEventState::KEYPAD)),
            57415 => return Some((KeyCode::Char('='), KeyEventState::KEYPAD)),
            57416 => return Some((KeyCode::Char(','), KeyEventState::KEYPAD)),
            57417 => return Some((KeyCode::Left, KeyEventState::KEYPAD)),
            57418 => return Some((KeyCode::Right, KeyEventState::KEYPAD)),
            57419 => return Some((KeyCode::Up, KeyEventState::KEYPAD)),
            57420 => return Some((KeyCode::Down, KeyEventState::KEYPAD)),
            57421 => return Some((KeyCode::PageUp, KeyEventState::KEYPAD)),
            57422 => return Some((KeyCode::PageDown, KeyEventState::KEYPAD)),
            57423 => return Some((KeyCode::Home, KeyEventState::KEYPAD)),
            57424 => return Some((KeyCode::End, KeyEventState::KEYPAD)),
            57425 => return Some((KeyCode::Insert, KeyEventState::KEYPAD)),
            57426 => return Some((KeyCode::Delete, KeyEventState::KEYPAD)),
            57358 => KeyCode::CapsLock,
            57359 => KeyCode::ScrollLock,
            57360 => KeyCode::NumLock,
            57361 => KeyCode::PrintScreen,
            57362 => KeyCode::Pause,
            57363 => KeyCode::Menu,
            57376..=57398 => KeyCode::F(13 + (codepoint - 57376) as u8),
            57428 => KeyCode::Media(MediaKeyCode::Play),
            57429 => KeyCode::Media(MediaKeyCode::Pause),
            57430 => KeyCode::Media(MediaKeyCode::PlayPause),
            57431 => KeyCode::Media(MediaKeyCode::Reverse),
            57432 => KeyCode::Media(MediaKeyCode::Stop),
            57433 => KeyCode::Media(MediaKeyCode::FastForward),
            57434 => KeyCode::Media(MediaKeyCode::Rewind),
            57435 => KeyCode::Media(MediaKeyCode::TrackNext),
            57436 => KeyCode::Media(MediaKeyCode::TrackPrevious),
            57437 => KeyCode::Media(MediaKeyCode::Record),
            57438 => KeyCode::Media(MediaKeyCode::LowerVolume),
            57439 => KeyCode::Media(MediaKeyCode::RaiseVolume),
            57440 => KeyCode::Media(MediaKeyCode::MuteVolume),
            57441 => KeyCode::Modifier(ModifierKeyCode::LeftShift),
            57442 => KeyCode::Modifier(ModifierKeyCode::LeftControl),
            57443 => KeyCode::Modifier(ModifierKeyCode::LeftAlt),
            57444 => KeyCode::Modifier(ModifierKeyCode::LeftSuper),
            57445 => KeyCode::Modifier(ModifierKeyCode::LeftHyper),
            57446 => KeyCode::Modifier(ModifierKeyCode::LeftMeta),
            57447 => KeyCode::Modifier(ModifierKeyCode::RightShift),
            57448 => KeyCode::Modifier(ModifierKeyCode::RightControl),
            57449 => KeyCode::Modifier(ModifierKeyCode::RightAlt),
            57450 => KeyCode::Modifier(ModifierKeyCode::RightSuper),
            57451 => KeyCode::Modifier(ModifierKeyCode::RightHyper),
            57452 => KeyCode::Modifier(ModifierKeyCode::RightMeta),
            57453 => KeyCode::Modifier(ModifierKeyCode::IsoLevel3Shift),
            57454 => KeyCode::Modifier(ModifierKeyCode::IsoLevel5Shift),
            _ => return None,
        };
        Some((keycode, KeyEventState::empty()))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn decodes_sgr_mouse_back_and_forward_buttons() {
            assert_eq!(
                parse_next_event(b"\x1B[<128;12;6M", false),
                ParseStep::Event(AppEvent::MouseBack, 12)
            );
            assert_eq!(
                parse_next_event(b"\x1B[<128;12;6m", false),
                ParseStep::Ignore(12)
            );
            assert_eq!(
                parse_next_event(b"\x1B[<144;12;6M", false),
                ParseStep::Event(AppEvent::MouseBack, 12)
            );
            assert_eq!(
                parse_next_event(b"\x1B[<160;12;6M", false),
                ParseStep::Ignore(12)
            );

            assert_eq!(
                parse_next_event(b"\x1B[<129;12;6M", false),
                ParseStep::Event(AppEvent::MouseForward, 12)
            );
            assert_eq!(
                parse_next_event(b"\x1B[<129;12;6m", false),
                ParseStep::Ignore(12)
            );
        }

        #[test]
        fn decodes_standard_sgr_mouse_clicks_drag_and_scroll() {
            assert_eq!(
                parse_next_event(b"\x1B[<0;10;5M", false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Mouse(MouseEvent {
                        kind: MouseEventKind::Down(MouseButton::Left),
                        column: 9,
                        row: 4,
                        modifiers: KeyModifiers::NONE,
                    })),
                    10
                )
            );
            assert_eq!(
                parse_next_event(b"\x1B[<2;10;5m", false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Mouse(MouseEvent {
                        kind: MouseEventKind::Up(MouseButton::Right),
                        column: 9,
                        row: 4,
                        modifiers: KeyModifiers::NONE,
                    })),
                    10
                )
            );
            assert_eq!(
                parse_next_event(b"\x1B[<32;10;5M", false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Mouse(MouseEvent {
                        kind: MouseEventKind::Drag(MouseButton::Left),
                        column: 9,
                        row: 4,
                        modifiers: KeyModifiers::NONE,
                    })),
                    11
                )
            );
            assert_eq!(
                parse_next_event(b"\x1B[<64;3;2M", false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Mouse(MouseEvent {
                        kind: MouseEventKind::ScrollUp,
                        column: 2,
                        row: 1,
                        modifiers: KeyModifiers::NONE,
                    })),
                    10
                )
            );
            assert_eq!(
                parse_next_event(b"\x1B[<65;3;2M", false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Mouse(MouseEvent {
                        kind: MouseEventKind::ScrollDown,
                        column: 2,
                        row: 1,
                        modifiers: KeyModifiers::NONE,
                    })),
                    10
                )
            );
        }

        #[test]
        fn decodes_kitty_csi_u_and_classic_keys() {
            assert_eq!(
                parse_next_event(b"\x1B[96;5u", false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Key(KeyEvent::new(
                        KeyCode::Char('`'),
                        KeyModifiers::CONTROL
                    ))),
                    7
                )
            );
            assert_eq!(
                parse_next_event(b"\x1B[32;5u", false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Key(KeyEvent::new(
                        KeyCode::Char(' '),
                        KeyModifiers::CONTROL
                    ))),
                    7
                )
            );
            assert_eq!(
                parse_next_event(b"\x1B[112;6u", false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Key(KeyEvent::new(
                        KeyCode::Char('p'),
                        KeyModifiers::CONTROL | KeyModifiers::SHIFT
                    ))),
                    8
                )
            );
            assert_eq!(
                parse_next_event(b"\x1B[97;1:3u", false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Key(KeyEvent::new_with_kind(
                        KeyCode::Char('a'),
                        KeyModifiers::NONE,
                        KeyEventKind::Release
                    ))),
                    9
                )
            );

            assert_eq!(
                parse_next_event(b"\x00", false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Key(KeyEvent::new(
                        KeyCode::Char(' '),
                        KeyModifiers::CONTROL
                    ))),
                    1
                )
            );
            assert_eq!(
                parse_next_event(b"\x0A", false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Key(KeyEvent::new(
                        KeyCode::Char('j'),
                        KeyModifiers::CONTROL
                    ))),
                    1
                )
            );
            assert_eq!(
                parse_next_event(b"\x1B,", false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Key(KeyEvent::new(
                        KeyCode::Char(','),
                        KeyModifiers::ALT
                    ))),
                    2
                )
            );
            assert_eq!(
                parse_next_event(b"\x1B.", false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Key(KeyEvent::new(
                        KeyCode::Char('.'),
                        KeyModifiers::ALT
                    ))),
                    2
                )
            );
            assert_eq!(
                parse_next_event(b"\x1B[1;5C", false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Key(KeyEvent::new(
                        KeyCode::Right,
                        KeyModifiers::CONTROL
                    ))),
                    6
                )
            );
            assert_eq!(
                parse_next_event(b"\x1BOP", false),
                ParseStep::Event(AppEvent::Crossterm(Event::Key(KeyCode::F(1).into())), 3)
            );
            assert_eq!(
                parse_next_event(b"\x1B[24~", false),
                ParseStep::Event(AppEvent::Crossterm(Event::Key(KeyCode::F(12).into())), 5)
            );
            assert_eq!(
                parse_next_event(b"\x1B[Z", false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Key(KeyEvent::new(
                        KeyCode::BackTab,
                        KeyModifiers::SHIFT
                    ))),
                    3
                )
            );
        }

        #[test]
        fn decodes_utf8_and_split_bracketed_paste() {
            let ntilde = "ñ".as_bytes();
            assert_eq!(
                parse_next_event(ntilde, false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Key(KeyEvent::new(
                        KeyCode::Char('ñ'),
                        KeyModifiers::NONE
                    ))),
                    ntilde.len()
                )
            );

            let rocket = "🚀".as_bytes();
            assert_eq!(
                parse_next_event(rocket, false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Key(KeyEvent::new(
                        KeyCode::Char('🚀'),
                        KeyModifiers::NONE
                    ))),
                    rocket.len()
                )
            );

            assert_eq!(
                parse_next_event(b"\x1B[200~hello", false),
                ParseStep::Incomplete
            );
            assert_eq!(
                parse_next_event(b"\x1B[200~hello\x1B[201~", false),
                ParseStep::Event(AppEvent::Crossterm(Event::Paste("hello".to_string())), 17)
            );
        }

        #[test]
        fn decodes_sgr_horizontal_and_modified_mouse_wheel_and_modify_other_keys() {
            let cases = [
                (
                    b"\x1B[<68;10;5M".as_slice(),
                    MouseEventKind::ScrollUp,
                    KeyModifiers::SHIFT,
                ),
                (
                    b"\x1B[<69;10;5M".as_slice(),
                    MouseEventKind::ScrollDown,
                    KeyModifiers::SHIFT,
                ),
                (
                    b"\x1B[<72;10;5M".as_slice(),
                    MouseEventKind::ScrollUp,
                    KeyModifiers::ALT,
                ),
                (
                    b"\x1B[<73;10;5M".as_slice(),
                    MouseEventKind::ScrollDown,
                    KeyModifiers::ALT,
                ),
                (
                    b"\x1B[<66;10;5M".as_slice(),
                    MouseEventKind::ScrollLeft,
                    KeyModifiers::NONE,
                ),
                (
                    b"\x1B[<67;10;5M".as_slice(),
                    MouseEventKind::ScrollRight,
                    KeyModifiers::NONE,
                ),
            ];
            for (seq, kind, modifiers) in cases {
                assert_eq!(
                    parse_next_event(seq, false),
                    ParseStep::Event(
                        AppEvent::Crossterm(Event::Mouse(MouseEvent {
                            kind,
                            column: 9,
                            row: 4,
                            modifiers,
                        })),
                        seq.len()
                    )
                );
            }

            assert_eq!(
                parse_next_event(b"\x1B[27;5;13~", false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Key(KeyEvent::new(
                        KeyCode::Enter,
                        KeyModifiers::CONTROL,
                    ))),
                    10
                )
            );
            assert_eq!(
                parse_next_event(b"\x1B[27;2;13~", false),
                ParseStep::Event(
                    AppEvent::Crossterm(Event::Key(KeyEvent::new(
                        KeyCode::Enter,
                        KeyModifiers::SHIFT,
                    ))),
                    10
                )
            );
        }
    }
}

#[cfg(not(unix))]
mod platform {
    use std::io;
    use std::time::Duration;

    use crossterm::event;

    use super::AppEvent;

    pub struct InputReader;

    impl InputReader {
        pub fn new() -> io::Result<Self> {
            Ok(Self)
        }

        pub fn poll_event(&mut self, timeout: Duration) -> io::Result<Option<AppEvent>> {
            if event::poll(timeout)? {
                Ok(Some(AppEvent::Crossterm(event::read()?)))
            } else {
                Ok(None)
            }
        }
    }
}

pub use platform::InputReader;
