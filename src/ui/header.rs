use super::{Theme, mono};
use crate::{State, client::Job};
use rune::{Cx, El, LineCap, Shape, Tx, canvas, row};

// All symbols use the same 20-point coordinate space, including the composer.
pub(super) const PLUS: &str = "M3 10H17 M10 3V17";
pub(super) const DOWN: &str = "M5 8L10 13L15 8";
pub(super) const SEND: &str = "M10 17V3 M3.5 9.5L10 3L16.5 9.5";
const GEAR: &str = "M8 3.2L8.5 1H11.5L12 3.2L13.6 3.9L15.6 2.9L17.1 4.4L16.1 6.4L16.8 8L19 8.5V11.5L16.8 12L16.1 13.6L17.1 15.6L15.6 17.1L13.6 16.1L12 16.8L11.5 19H8.5L8 16.8L6.4 16.1L4.4 17.1L2.9 15.6L3.9 13.6L3.2 12L1 11.5V8.5L3.2 8L3.9 6.4L2.9 4.4L4.4 2.9L6.4 3.9L8 3.2Z M13 10A3 3 0 1 1 7 10A3 3 0 1 1 13 10Z";
const CLOCK: &str = "M18 10A8 8 0 1 1 2 10A8 8 0 1 1 18 10Z M10 5V10L14 12";
const PIN: &str = "M10.5 2L18 9.5L15 10L11 14L10.5 17L3 9.5L6 9L10 5Z";
const MINUS: &str = "M3.5 10H16.5";
const EXPAND: &str = "M4 16L16 4M6 4H16V14";

pub(super) fn symbol(path: &str, ink: rune::Color, stroke: f32) -> El {
    canvas(Shape::new().stroke_svg(path, stroke, LineCap::Round, ink)).size(20., 20.)
}

impl Theme {
    pub(super) fn icon(
        self,
        key: &str,
        title: &str,
        icon: El,
        action: impl Fn(&mut State, &mut Tx) + 'static,
    ) -> El {
        row()
            .key(key.to_owned())
            .size(32., 32.)
            .radius(9.)
            .center()
            .fill(self.chip)
            .hover(self.line)
            .role("button")
            .label(title.to_owned())
            .help(title.to_owned())
            .focusable(true)
            .on_press(action)
            .child(icon)
    }

    pub(super) fn toolbar(self, top: El, pinned: bool) -> El {
        let ink = if pinned { self.accent } else { self.ink };
        let mut pin = Shape::new().stroke_svg(PIN, 1.6, LineCap::Round, ink).line(
            [2., 18.],
            [6.75, 13.25],
            1.7,
            LineCap::Round,
            ink,
        );
        if pinned {
            pin = pin.fill_svg(PIN, ink);
        }
        top.child(self.icon(
            "settings",
            "Settings",
            symbol(GEAR, self.ink, 1.55),
            |s, _| s.settings = true,
        ))
        .child(self.icon(
            "history",
            "Archive",
            symbol(CLOCK, self.ink, 1.75),
            |s, _| s.archive = true,
        ))
        .child(
            self.icon(
                "pin",
                if pinned {
                    "Unpin window"
                } else {
                    "Pin above other windows"
                },
                canvas(pin).size(20., 20.),
                |s, _| s.desktop.toggle_pin(),
            )
            .fill(if pinned {
                self.accent.alpha(0.18)
            } else {
                self.chip
            }),
        )
        .child(
            self.icon("mini", "Collapse", symbol(MINUS, self.ink, 2.), |s, tx| {
                s.collapse(tx)
            }),
        )
        .child(self.icon(
            "full",
            "Fullscreen",
            symbol(EXPAND, self.ink, 1.9),
            |s, tx| s.desktop.fullscreen(tx),
        ))
    }
}

// Schedule only the next expression change. Keep the logo width stable even
// when the system falls back to a different font for a particular glyph.
fn expression(jobs: &[Job], now: i64) -> (&'static str, i64) {
    let mut waiting = false;
    let mut working = false;
    let mut speaking = false;
    for job in jobs.iter().filter(|j| !j.archived && j.active()) {
        waiting |= !job.busy();
        working |= job.busy();
        speaking |= job.activity() == "Replying";
    }
    let (frames, step): (&[&str], i64) = if speaking {
        (&["[●‿●]", "[●o●]", "[●_●]", "[●°●]"], 200)
    } else if working {
        (&["[●‿●]", "[•‿•]", "[¬_¬]", "[°_°]", "[•_•]", "[~_~]"], 320)
    } else if waiting {
        (&["[°_°]", "[●_●]"], 750)
    } else {
        let phase = now.rem_euclid(4400);
        return if phase < 4250 {
            ("[●‿●]", 4250 - phase)
        } else {
            ("[−‿−]", 4400 - phase)
        };
    };
    (
        frames[now.div_euclid(step).rem_euclid(frames.len() as i64) as usize],
        step - now.rem_euclid(step),
    )
}

pub(super) fn face(s: &State, cx: &Cx<State>, t: Theme, size: f32) -> El {
    let glyphs = if s.connected && !cx.system_reduced_motion() {
        let now = cx.unix_ms();
        let (glyphs, delay) = expression(&s.jobs, now);
        cx.wake_at_unix(now + delay);
        glyphs
    } else {
        "[●‿●]"
    };
    row()
        .w(size * 3.12)
        .center()
        .key("header-face")
        .child(mono(glyphs, size, t.accent))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn animation_responds_to_activity_and_ignores_old_jobs() {
        let mut job = Job {
            status: "Working".into(),
            ..Job::default()
        };
        let at = |j: &Job, time| expression(std::slice::from_ref(j), time).0;
        assert_ne!(at(&job, 0), at(&job, 320));
        job.stream = "Live".into();
        assert_ne!(at(&job, 0), at(&job, 200));
        job.status = "Approval".into();
        assert_ne!(at(&job, 0), at(&job, 750));
        job.archived = true;
        assert_eq!(at(&job, 0), at(&job, 750));
        assert_ne!(at(&job, 0), at(&job, 4260));
    }
}
