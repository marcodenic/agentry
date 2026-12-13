use super::State;
use rune::{AppHandle, KeepAwakeGuard, PowerEvent, Tx, WindowHandle};
use std::time::Duration;
#[derive(Debug, PartialEq)]
enum Idle {
    Windowed,
    Prepare,
    Present,
}

#[derive(Default)]
pub struct Presence {
    pub app: Option<AppHandle<State>>,
    pub window: Option<WindowHandle>,
    wake: Option<KeepAwakeGuard>,
    saved: Option<(bool, bool, bool)>,
    blocked: u8,
    dismissed: bool,
    last: f64,
    pub manual: bool,
    pub pinned: bool,
}
impl Presence {
    pub fn toggle_pin(&mut self) {
        self.pinned = !self.pinned;
        if let Some(w) = &self.window {
            w.set_always_on_top(self.pinned);
        }
    }
    pub fn full(&self) -> bool {
        self.manual || self.saved.is_some()
    }
    fn present(&self, on: bool, tx: &mut Tx) {
        // Never fade private labels or a draft into the room display.
        tx.settle_keep_scroll();
        #[cfg(target_os = "macos")]
        if let Some(id) = self.window.as_ref().and_then(WindowHandle::window_number) {
            unsafe extern "C" {
                fn present_board(id: i32, show: bool) -> bool;
            }
            // Rune runs UI callbacks on the main thread. Only pass our own window number.
            if unsafe { present_board(id as i32, on) } {
                return;
            }
        }
        // The AppKit bridge saves and restores the native window level.
        // Match it when the window has to use Rune's fullscreen fallback.
        if let Some(w) = &self.window {
            w.set_always_on_top(on || self.pinned);
        }
        tx.set_full_screen(on)
    }
    pub fn fullscreen(&mut self, tx: &mut Tx) {
        if self.saved.is_some() {
            self.escape(tx);
            return;
        }
        self.manual = !self.manual;
        self.present(self.manual, tx)
    }
    pub fn toggle(&self) {
        if let Some(a) = &self.app {
            if a.is_visible() && a.is_minimized() != Some(true) {
                a.hide()
            } else {
                a.open()
            }
        }
    }
    pub fn hide(&self) {
        if let Some(a) = &self.app {
            a.hide()
        }
    }
    pub fn escape(&mut self, tx: &mut Tx) {
        if self.saved.is_some() {
            self.dismissed = true;
            self.wake = None;
            self.restore(tx)
        } else if self.manual {
            self.manual = false;
            self.present(false, tx)
        } else {
            self.hide()
        }
    }
    pub fn power(&mut self, event: PowerEvent, tx: &mut Tx) {
        match event {
            PowerEvent::ScreenLocked => self.blocked |= 1,
            PowerEvent::WillSleep => self.blocked |= 2,
            PowerEvent::SessionInactive => self.blocked |= 4,
            PowerEvent::ScreenUnlocked => self.blocked &= !1,
            PowerEvent::DidWake { .. } => self.blocked &= !2,
            PowerEvent::SessionActive => self.blocked &= !4,
            _ => return,
        }
        self.dismissed = true;
        self.restore(tx);
        self.wake = None
    }
    fn restore(&mut self, tx: &mut Tx) {
        if let Some((visible, minimized, full)) = self.saved.take() {
            if !full {
                self.present(false, tx)
            }
            if let Some(a) = &self.app {
                if minimized {
                    a.minimize()
                } else if !visible {
                    a.hide()
                }
            }
        }
    }
    fn idle_state(&mut self, active: bool, idle: f64, limit: f64) -> Idle {
        let returned = idle < self.last || idle < 0.5;
        self.last = idle;
        if returned {
            self.dismissed = false;
        }
        if !active || returned || self.blocked != 0 || self.dismissed || limit <= 0. {
            return Idle::Windowed;
        }
        if idle >= limit {
            Idle::Present
        } else if idle + 5. >= limit {
            // Acquire the display assertion before macOS blanks the screen.
            // The board itself stays windowed until the actual threshold.
            Idle::Prepare
        } else {
            Idle::Windowed
        }
    }
    pub fn tick(&mut self, active: bool, idle: f64, limit: f64, tx: &mut Tx) {
        let state = self.idle_state(active, idle, limit);
        if state != Idle::Present {
            self.restore(tx);
        }
        if state == Idle::Windowed {
            self.wake = None;
            return;
        }
        if self.wake.is_none() {
            self.wake = KeepAwakeGuard::display("Agentry is working").ok()
        }
        if state == Idle::Present
            && !self.full()
            && let (Some(a), Some(w)) = (&self.app, &self.window)
        {
            let full = w.placement().is_some_and(|p| p.full_screen);
            self.saved = Some((a.is_visible(), a.is_minimized() == Some(true), full));
            a.open();
            if !full {
                self.present(true, tx)
            }
        }
    }
}

pub fn probe(h: AppHandle<State>) {
    std::thread::spawn(move || {
        for n in 0..=8 {
            std::thread::sleep(Duration::from_millis(1100));
            eprintln!(
                "step={n} visible={} shortcutErrors={:?} idle={:?}",
                h.is_visible(),
                h.take_shortcut_errors(),
                rune::system_idle_time()
            );
            h.update(move |s, tx| {
                if n == 6 || n == 7 {
                    s.toggle_dock();
                }
                let d = &mut s.desktop;
                eprintln!(
                    "window={:?}, wake={}",
                    d.window.as_ref().and_then(|w| w.placement()),
                    d.wake.is_some()
                );
                match n {
                    0 | 1 => d.toggle(),
                    2 => d.tick(true, 10., 5., tx),
                    4 => d.tick(true, 0., 5., tx),
                    5 => d.tick(false, 0., 5., tx),
                    8 => tx.quit(),
                    _ => {}
                }
            });
        }
    });
}
pub fn timeout() -> f64 {
    if let Ok(t) = std::env::var("AGENTRY_IDLE_SECONDS")
        && let Ok(n) = t.parse::<f64>()
        && n.is_finite()
    {
        return n;
    }
    #[cfg(target_os = "macos")]
    {
        let Ok(output) = std::process::Command::new("/usr/bin/pmset")
            .args(["-g", "live"])
            .output()
        else {
            return 0.;
        };
        display_timeout(&String::from_utf8_lossy(&output.stdout))
    }
    #[cfg(not(target_os = "macos"))]
    {
        0.
    }
}

// A screen saver can start much earlier than display sleep. If the current
// power profile has no display timer, never take over the screen on a guess.
fn display_timeout(settings: &str) -> f64 {
    settings
        .lines()
        .find_map(|line| {
            let mut fields = line.split_whitespace();
            if fields.next()? != "displaysleep" {
                return None;
            }
            fields.next()?.parse::<u32>().ok()
        })
        .unwrap_or(0) as f64
        * 60.
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_presentation_waits_for_sleep_and_honours_dismissal() {
        let mut p = Presence::default();
        assert_eq!(p.idle_state(true, 45., 600.), Idle::Windowed);
        assert_eq!(p.idle_state(true, 599., 600.), Idle::Prepare);
        assert_eq!(p.idle_state(true, 600., 600.), Idle::Present);
        p.dismissed = true;
        assert_eq!(p.idle_state(true, 601., 600.), Idle::Windowed);
        assert_eq!(p.idle_state(true, 0., 600.), Idle::Windowed);
        assert_eq!(p.idle_state(false, 600., 600.), Idle::Windowed);
        assert_eq!(p.idle_state(true, 600., 0.), Idle::Windowed);
        p.blocked = 1;
        assert_eq!(p.idle_state(true, 600., 600.), Idle::Windowed);
        p.blocked = 0;
        assert_eq!(p.idle_state(true, 600., 600.), Idle::Present);
        assert_eq!(p.idle_state(true, 0., 600.), Idle::Windowed);
    }
    #[test]
    fn only_use_the_display_sleep_timer() {
        assert_eq!(
            display_timeout(" sleep 1\n displaysleep 10 (prevented by Agentry)"),
            600.
        );
        assert_eq!(display_timeout(" displaysleep 0"), 0.);
        assert_eq!(display_timeout(" sleep 5"), 0.);
    }
}
