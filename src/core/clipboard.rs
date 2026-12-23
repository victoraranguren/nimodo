use std::io::Write;

/// System clipboard bridge backed by `arboard` (X11 + Wayland) with in-memory + OSC 52 fallback.
pub struct ClipboardService {
    system: Option<arboard::Clipboard>,
    fallback: String,
}

impl Default for ClipboardService {
    fn default() -> Self {
        Self::new()
    }
}

impl ClipboardService {
    pub fn new() -> Self {
        let system = arboard::Clipboard::new().ok();
        Self {
            system,
            fallback: String::new(),
        }
    }

    pub fn set_text(&mut self, text: &str) {
        self.fallback = text.to_string();
        if let Some(cb) = &mut self.system
            && cb.set_text(text.to_string()).is_ok()
        {
            return;
        }
        // Fallback: send OSC 52 sequence so modern terminals (Ghostty, Kitty, WezTerm, Alacritty)
        // copy straight into the OS clipboard even over SSH or headless sessions.
        emit_osc52(text);
    }

    pub fn get_text(&mut self) -> String {
        if let Some(cb) = &mut self.system
            && let Ok(text) = cb.get_text()
            && !text.is_empty()
        {
            self.fallback = text.clone();
            return text;
        }
        self.fallback.clone()
    }
}

fn emit_osc52(text: &str) {
    let encoded = base64_encode(text.as_bytes());
    let mut stdout = std::io::stdout();
    let _ = write!(stdout, "\x1b]52;c;{encoded}\x07");
    let _ = stdout.flush();
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}
