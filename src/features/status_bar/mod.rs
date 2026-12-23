pub mod view;

use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub struct ToastMessage {
    pub text: String,
    pub kind: ToastKind,
    expires_at: Instant,
}

#[derive(Debug, Default)]
pub struct StatusBarState {
    toast: Option<ToastMessage>,
}

impl StatusBarState {
    pub fn notify(&mut self, text: impl Into<String>, kind: ToastKind) {
        self.toast = Some(ToastMessage {
            text: text.into(),
            kind,
            expires_at: Instant::now() + Duration::from_secs(4),
        });
    }

    pub fn active_toast(&mut self) -> Option<&ToastMessage> {
        if let Some(t) = &self.toast
            && Instant::now() > t.expires_at
        {
            self.toast = None;
        }
        self.toast.as_ref()
    }
}
