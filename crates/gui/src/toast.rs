use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastState {
    pub kind: ToastKind,
    pub message: String,
    pub reveal_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastPlacement {
    Hidden,
    BottomCenter,
    TopCenter,
}

#[derive(Debug, Default, Clone)]
pub struct ToastSlot {
    state: Option<ToastState>,
    gen_id: u64,
}

impl ToastSlot {
    pub fn current(&self) -> Option<&ToastState> {
        self.state.as_ref()
    }

    pub fn set(
        &mut self,
        kind: ToastKind,
        message: String,
        reveal_path: Option<PathBuf>,
    ) -> (u64, Option<Duration>) {
        self.gen_id = self.gen_id.wrapping_add(1);
        let dur = auto_dismiss_duration(kind, reveal_path.is_some());
        self.state = Some(ToastState {
            kind,
            message,
            reveal_path,
        });
        (self.gen_id, dur)
    }

    pub fn upgrade_to_warning_append(&mut self, extra_line: &str) -> Option<(u64, Duration)> {
        let toast = self.state.as_mut()?;
        toast.kind = ToastKind::Warning;
        toast.message.push('\n');
        toast.message.push_str(extra_line);
        self.gen_id = self.gen_id.wrapping_add(1);
        let dur = auto_dismiss_duration(ToastKind::Warning, toast.reveal_path.is_some())?;
        Some((self.gen_id, dur))
    }

    pub fn dismiss(&mut self) -> bool {
        self.gen_id = self.gen_id.wrapping_add(1);
        self.state.take().is_some()
    }

    pub fn dismiss_non_error(&mut self) -> bool {
        if self.state.as_ref().is_some_and(|t| t.kind != ToastKind::Error) {
            return self.dismiss();
        }
        false
    }

    pub fn expire(&mut self, gen_id: u64) -> bool {
        if self.gen_id == gen_id {
            return self.state.take().is_some();
        }
        false
    }
}

pub fn auto_dismiss_duration(kind: ToastKind, has_reveal: bool) -> Option<Duration> {
    match kind {
        ToastKind::Success if has_reveal => Some(Duration::from_secs(6)),
        ToastKind::Success => Some(Duration::from_secs(4)),
        ToastKind::Warning => Some(Duration::from_secs(8)),
        ToastKind::Error => None,
    }
}

pub fn toast_placement(kind: ToastKind, dimmed_modal_open: bool) -> ToastPlacement {
    if !dimmed_modal_open {
        return ToastPlacement::BottomCenter;
    }
    match kind {
        ToastKind::Success => ToastPlacement::Hidden,
        ToastKind::Warning | ToastKind::Error => ToastPlacement::TopCenter,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_dismiss_durations_cover_all_toast_kinds() {
        assert_eq!(auto_dismiss_duration(ToastKind::Success, false), Some(Duration::from_secs(4)));
        assert_eq!(auto_dismiss_duration(ToastKind::Success, true), Some(Duration::from_secs(6)));
        assert_eq!(auto_dismiss_duration(ToastKind::Warning, false), Some(Duration::from_secs(8)));
        assert_eq!(auto_dismiss_duration(ToastKind::Warning, true), Some(Duration::from_secs(8)));
        assert_eq!(auto_dismiss_duration(ToastKind::Error, false), None);
        assert_eq!(auto_dismiss_duration(ToastKind::Error, true), None);
    }

    #[test]
    fn toast_generation_ignores_stale_timers_and_honors_latest() {
        let mut slot = ToastSlot::default();
        let (gen1, dur1) = slot.set(ToastKind::Success, "applied".to_string(), Some(PathBuf::from("dir")));
        assert_eq!(dur1, Some(Duration::from_secs(6)));
        let (gen2, dur2) = slot.set(ToastKind::Success, "undone".to_string(), None);
        assert_ne!(gen1, gen2);
        assert_eq!(dur2, Some(Duration::from_secs(4)));
        assert!(!slot.expire(gen1));
        assert!(slot.current().is_some());
        assert!(slot.expire(gen2));
        assert!(slot.current().is_none());
    }

    #[test]
    fn dismiss_cancels_pending_timer_and_dismiss_non_error_preserves_errors() {
        let mut slot = ToastSlot::default();
        let (gen_ok, _) = slot.set(ToastKind::Success, "ok".to_string(), None);
        assert!(slot.dismiss_non_error());
        assert!(slot.current().is_none());
        assert!(!slot.expire(gen_ok));

        let (gen_warn, _) = slot.set(ToastKind::Warning, "warn".to_string(), None);
        assert!(slot.dismiss_non_error());
        assert!(slot.current().is_none());
        assert!(!slot.expire(gen_warn));

        slot.set(ToastKind::Error, "err".to_string(), None);
        assert!(!slot.dismiss_non_error());
        assert!(slot.current().is_some());
        assert!(slot.dismiss());
        assert!(slot.current().is_none());
    }

    #[test]
    fn upgrade_to_warning_bumps_generation_and_extends_timeout() {
        let mut slot = ToastSlot::default();
        let (gen1, _) = slot.set(ToastKind::Success, "applied".to_string(), Some(PathBuf::from("p")));
        let (gen2, dur2) = slot.upgrade_to_warning_append("hook missing").unwrap();
        assert_ne!(gen1, gen2);
        assert_eq!(dur2, Duration::from_secs(8));
        assert_eq!(slot.current().unwrap().kind, ToastKind::Warning);
        assert_eq!(slot.current().unwrap().message, "applied\nhook missing");
        assert!(!slot.expire(gen1));
        assert!(slot.current().is_some());
        assert!(slot.expire(gen2));
        assert!(slot.current().is_none());
    }

    #[test]
    fn placement_never_blocks_bottom_modal_buttons() {
        assert_eq!(toast_placement(ToastKind::Success, false), ToastPlacement::BottomCenter);
        assert_eq!(toast_placement(ToastKind::Warning, false), ToastPlacement::BottomCenter);
        assert_eq!(toast_placement(ToastKind::Error, false), ToastPlacement::BottomCenter);
        assert_eq!(toast_placement(ToastKind::Success, true), ToastPlacement::Hidden);
        assert_eq!(toast_placement(ToastKind::Warning, true), ToastPlacement::TopCenter);
        assert_eq!(toast_placement(ToastKind::Error, true), ToastPlacement::TopCenter);
    }
}
