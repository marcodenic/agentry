use super::State;
use rune::{AppHandle, KeepAwakeGuard, PowerEvent, Tx, WindowHandle};
use std::time::Duration;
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
    pub unpinned: bool,
}
impl Presence {
    pub fn full(&self) -> bool {
        self.manual || self.saved.is_some()
    }
    fn present(&self, on: bool, tx: &mut Tx) {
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
            if let Some(w) = &self.window {
                w.set_always_on_top(!self.unpinned)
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
    pub fn tick(&mut self, active: bool, idle: f64, limit: f64, tx: &mut Tx) {
        let returned = idle < self.last || idle < 0.5;
        self.last = idle;
        if returned {
            self.dismissed = false;
        }
        if !active || self.blocked != 0 || limit <= 0. {
            self.wake = None;
            self.restore(tx);
            return;
        }
        if self.wake.is_none() {
            self.wake = KeepAwakeGuard::display("Agentry is working").ok()
        }
        if returned {
            self.restore(tx);
            return;
        }
        if self.saved.is_none()
            && !self.dismissed
            && idle >= limit
            && let (Some(a), Some(w)) = (&self.app, &self.window)
        {
            let full = self.manual || w.placement().is_some_and(|p| p.full_screen);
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
        for n in 0..=6 {
            std::thread::sleep(Duration::from_millis(1100));
            eprintln!(
                "step={n} visible={} shortcutErrors={:?} idle={:?}",
                h.is_visible(),
                h.take_shortcut_errors(),
                rune::system_idle_time()
            );
            h.update(move |s, tx| {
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
                    6 => tx.quit(),
                    _ => {}
                }
            });
        }
    });
}
pub fn timeout() -> f64 {
    if let Ok(t) = std::env::var("AGENTRY_IDLE_SECONDS")
        && let Ok(n) = t.parse::<f64>()
    {
        return n;
    }
    #[cfg(target_os = "macos")]
    {
        fn read(bin: &str, args: &[&str]) -> String {
            std::process::Command::new(bin)
                .args(args)
                .output()
                .map(|v| String::from_utf8_lossy(&v.stdout).into_owned())
                .unwrap_or_default()
        }
        let sleep = read("/usr/bin/pmset", &["-g", "live"])
            .lines()
            .find_map(|line| {
                let mut fields = line.split_whitespace();
                (fields.next() == Some("displaysleep"))
                    .then(|| fields.next()?.parse::<u64>().ok())
                    .flatten()
            })
            .map(|n| 60 * n);
        let saver = read(
            "/usr/bin/defaults",
            &["-currentHost", "read", "com.apple.screensaver", "idleTime"],
        )
        .trim()
        .parse::<u64>()
        .ok();
        if sleep.is_some() || saver.is_some() {
            return [sleep, saver]
                .into_iter()
                .flatten()
                .filter(|i| *i > 0)
                .min()
                .unwrap_or(0) as f64;
        }
    }
    300.
}
