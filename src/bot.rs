//! Native ASCII activity indicator. The same central bead becomes the
//! resting face, a bouncing dot, the tip of a pencil, or the hub of an orbit.
mod ascii;
mod palettes;
mod roster;
mod shapes;
use super::{State, client::Job};
use ascii::{Canvas, Head};
pub(crate) use palettes::Colour;
pub(crate) use roster::{Look, Roster};
use rune::{Cx, El, Pixels, SurfaceFit, el};
pub(crate) use shapes::Shape;
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    f32::consts::{PI, TAU},
    time::Instant,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Activity {
    Idle,
    Starting,
    Thinking,
    Searching,
    Writing,
    Running,
    Progress,
    Delegating,
    Listening,
    Replying,
    Review,
    Failed,
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn window(t: f32, start: f32, end: f32, ramp: f32) -> f32 {
    ease((t - start) / ramp) * ease((end - t) / ramp)
}

impl Activity {
    fn from_status(status: &str) -> Self {
        match status {
            "Idle" | "Done" | "Stopped" => Self::Idle,
            "Starting" => Self::Starting,
            "Searching" => Self::Searching,
            "Editing" => Self::Writing,
            "Running" => Self::Running,
            "Testing" | "Checking" => Self::Progress,
            "Delegating" => Self::Delegating,
            "Needs you" | "Approval" => Self::Listening,
            "Replying" => Self::Replying,
            "Review" => Self::Review,
            "Failed" => Self::Failed,
            _ => Self::Thinking,
        }
    }

    fn folded(self, t: f32) -> f32 {
        match self {
            Self::Idle | Self::Listening | Self::Review => 0.,
            Self::Starting => ease((t - 1.2) / 0.3),
            Self::Thinking => 1. - window(t % 12., 8., 12., 0.34),
            Self::Searching => window(t % 12., 4., 8., 0.28),
            Self::Progress => 1. - window(t % 4., 2.5, 4., 0.25),
            _ => 1.,
        }
    }

    fn transition(self, t: f32, initial: f32) -> f32 {
        let target = self.folded(t);
        if t >= 0.3 {
            target
        } else {
            initial + (target - initial) * ease(t / 0.3)
        }
    }

    fn still(self) -> u64 {
        match self {
            Self::Idle => 0,
            Self::Review => 1450,
            Self::Starting => 500,
            Self::Searching => 5240,
            Self::Writing => 1280,
            Self::Delegating => 1010,
            Self::Failed => 1500,
            _ => 900,
        }
    }
}

// A job keeps its phase across stream deltas, board reordering, and opening
// its transcript. Preserve the current size if a tool changes mid-transition.
#[derive(Clone, Copy)]
struct Motion {
    activity: Activity,
    since: Instant,
    initial_fold: f32,
}

#[derive(Default)]
pub struct Motions(HashMap<String, Motion>);
impl Motions {
    pub fn update(&mut self, job: &Job) {
        let activity = Activity::from_status(job.activity());
        if activity == Activity::Idle {
            self.0.remove(&job.id);
            return;
        }
        let prior = self.0.get(&job.id);
        if prior.is_some_and(|m| m.activity == activity) {
            return;
        }
        let now = Instant::now();
        let initial_fold = prior.map_or(0., |m| {
            m.activity
                .transition(now.duration_since(m.since).as_secs_f32(), m.initial_fold)
        });
        self.0.insert(
            job.id.clone(),
            Motion {
                activity,
                since: now,
                initial_fold,
            },
        );
    }

    fn pose(&self, clock: Option<&Cx<State>>, job: Option<&Job>, large: bool) -> Pose {
        let activity = job.map_or(Activity::Idle, |j| Activity::from_status(j.activity()));
        if let Some(cx) = clock {
            let now = cx.unix_ms();
            let motion = job.and_then(|j| self.0.get(&j.id)).copied();
            let elapsed = motion.map_or(0, |m| m.since.elapsed().as_millis() as u64);
            let resting =
                activity == Activity::Idle || activity == Activity::Review && elapsed >= 1600;
            if resting {
                // Stagger glances and sleep between them, especially in long archives.
                let offset = job.map_or(0, |j| {
                    j.id.bytes().fold(0_i64, |a, b| (a * 31 + b as i64) % 86)
                });
                let phase = (now.div_euclid(50) * 50 + offset * 100).rem_euclid(8600);
                let (ms, wait) = match phase {
                    0..=2999 => (0, 3000 - phase),
                    3000..=3649 | 5350..=5999 => (phase, 50),
                    3650..=5349 => (3650, 5350 - phase),
                    _ => (0, 8600 - phase),
                };
                cx.wake_at_unix(now - now.rem_euclid(50) + wait);
                Pose::new(Activity::Idle, ms as u64, 0., large)
            } else if activity == Activity::Failed && elapsed % 2200 >= 800 {
                // Keep the alert visible, sleeping between brief shakes.
                cx.wake_at_unix(now + (2200 - elapsed % 2200) as i64);
                Pose::new(activity, activity.still(), 1., large)
            } else {
                let step = if activity == Activity::Listening {
                    100
                } else {
                    50
                };
                cx.wake_at_unix(now - now.rem_euclid(step) + step);
                Pose::new(
                    activity,
                    elapsed.saturating_sub(now.rem_euclid(step) as u64),
                    motion.map_or(0., |m| m.initial_fold),
                    large,
                )
            }
        } else {
            Pose::new(activity, activity.still(), 0., large)
        }
    }

    pub fn board_face(&self, clock: Option<&Cx<State>>, job: &Job, look: Look, size: f32) -> El {
        self.pose(clock, Some(job), size > 84.).display(look, size)
    }

    pub fn face(
        &self,
        clock: Option<&Cx<State>>,
        job: Option<&Job>,
        large: bool,
        look: Look,
    ) -> El {
        let pose = self.pose(clock, job, large);
        let (w, h) = if large { (222., 188.) } else { (55., 47.) };
        el().size(w, h).center().child(pose.display(look, h))
    }
}

/// Match the original icon's upward glance using the board's ASCII face.
pub(crate) fn dock_icon() -> El {
    let mut canvas = Canvas::for_icon();
    canvas.head(
        Head {
            gaze: (0.44, -0.22),
            tilt: -0.39,
            ..Head::default()
        },
        0.,
        (0., 0.),
        0.,
    );
    el().size(182., 182.)
        .pixels_fit(&canvas.finish(), SurfaceFit::Fit)
}

impl Look {
    pub fn preview(self, size: f32) -> El {
        Pose::new(Activity::Idle, 0, 0., size > 84.).display(self, size)
    }

    pub fn alert(self, size: f32) -> El {
        Pose::new(Activity::Failed, Activity::Failed.still(), 1., size > 84.).display(self, size)
    }

    pub fn worker_face(
        self,
        clock: Option<&Cx<State>>,
        index: usize,
        active: bool,
        size: f32,
    ) -> El {
        self.worker(index)
            .portrait(clock.filter(|_| active), index, size)
    }

    // Stagger the glances of bots shown together.
    pub fn portrait(self, clock: Option<&Cx<State>>, index: usize, size: f32) -> El {
        let pose = if let Some(cx) = clock {
            let tick = cx.unix_ms().div_euclid(100);
            cx.wake_at_unix((tick + 1) * 100);
            let ms = (tick * 100 + index as i64 * 1400).rem_euclid(4400) as u64;
            Pose::new(Activity::Listening, ms, 0., size > 84.)
        } else {
            return self.preview(size);
        };
        pose.display(self, size)
    }
}

impl Pose {
    fn display(self, look: Look, size: f32) -> El {
        let pose = Self { look, ..self };
        let image = CACHE.with_borrow_mut(|cache| {
            let image = cache
                .iter()
                .position(|(p, _)| *p == pose)
                .and_then(|i| cache.remove(i))
                .map_or_else(|| pose.render(), |(_, image)| image);
            cache.push_front((pose, image.clone()));
            cache.truncate(24);
            image
        });
        el().size(size, size).pixels_fit(&image, SurfaceFit::Fit)
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Pose {
    look: Look,
    activity: Activity,
    ms: u64,
    fold: f32,
    large: bool,
}
thread_local! {
    static CACHE: RefCell<VecDeque<(Pose, Pixels)>> = const { RefCell::new(VecDeque::new()) };
}

impl Pose {
    fn new(activity: Activity, ms: u64, initial: f32, large: bool) -> Self {
        let t = ms as f32 / 1000.;
        let fold = activity.transition(t, initial);
        Self {
            look: Look::default(),
            activity,
            ms,
            fold,
            large,
        }
    }

    fn render(self) -> Pixels {
        use Activity::*;
        let look = if self.activity == Failed {
            Look {
                colour: Colour::Red,
                ..self.look
            }
        } else {
            self.look
        };
        let mut c = Canvas::new(self.large, look);
        let t = self.ms as f32 / 1000.;
        let f = self.fold;
        let mut face = Head::default();
        let mut center = (0., 0.);
        let mut radius = 0.215;
        match self.activity {
            Idle => {
                let look = window(t, 3.25, 5.75, 0.4);
                face.blink = window(t, 3.04, 3.28, 0.1).max(window(t, 5.76, 6., 0.1));
                face.gaze = (0.29 * look, -0.21 * look);
                face.tilt = -0.28 * look;
                face.lift = 0.025 * look;
            }
            Starting if t < 1.2 => {
                face.blink = 1. - ease((t - 0.42) / 0.16);
                let burst = ease((t - 0.45) / 0.75);
                face.lift = 0.065 * (PI * burst).sin();
                for i in 0..10 {
                    let a = TAU * i as f32 / 10.;
                    let r = 0.64 + 0.30 * burst;
                    c.ball((r * a.cos(), r * a.sin()), 0.055, (PI * burst).sin());
                }
            }
            Starting | Thinking if t % 12. < 4. => {
                let spread = f * (1. - ease((t % 12. - 3.73) / 0.27));
                for i in -1..=1 {
                    let x = i as f32;
                    let beat = (t / 1.4 - x / 3.).rem_euclid(1.);
                    let peak = (-22. * beat.min(1. - beat).powi(2)).exp();
                    let y = -0.09 * peak * spread;
                    let r = 0.18 + 0.045 * peak;
                    if i == 0 {
                        center.1 = y;
                        radius = r;
                    } else {
                        c.ball((x * 0.59 * spread, y), r * spread, 0.5 + 0.5 * peak);
                    }
                }
            }
            Starting | Thinking => {
                let p = t % 12.;
                orbit(&mut c, t, window(p, 4., 8., 0.25) * f);
                face.blink = window(p, 9.6, 9.85, 0.1);
                face.gaze = (0.12, -0.13);
                face.tilt = 0.17 + 0.1 * (1.6 * t).sin();
            }
            Searching => {
                let x = (1.3 * t).sin();
                face.gaze = (0.32 * x, -0.06);
                face.tilt = 0.16 * x;
                for i in 0..3 {
                    let phase = (t / 1.3 + i as f32 / 3.).fract();
                    c.ring((0., 0.), 0.2 + 0.72 * phase, 0., 1., (1. - phase) * f);
                }
            }
            Progress => {
                let p = t % 4.;
                let sweep = (p / 2.125).min(1.);
                c.ring((0., 0.), 0.68, 0., 1., 0.16 * f);
                if sweep > 0. {
                    c.ring((0., 0.), 0.68, -PI / 2., sweep, f);
                }
                face.blink = window(p, 3., 3.26, 0.12);
            }
            Delegating => orbit(&mut c, t, ease((f - 0.55) / 0.45)),
            Replying => {
                // A changing envelope drives matching pairs outwards from the speaker.
                let level = 0.48 + 0.30 * (t * 1.3).cos() + 0.22 * (t * 3.4).sin();
                for i in -2..=2 {
                    let x = i as f32;
                    let pulse = level * (0.55 + 0.45 * (t * 12. - x.abs() * 1.05).sin());
                    let y = -0.055 * pulse;
                    let r = 0.073 + 0.09 * pulse;
                    if i == 0 {
                        center.1 = y;
                        radius = r;
                    } else {
                        c.ball((0.4 * x * f, y * f), r * f, 1.);
                    }
                }
            }
            Writing => {
                center = pen(&mut c, t, f);
                radius = 0.14;
                if f >= 1. {
                    // The drawn nib replaces the folded bead.
                    return c.finish();
                }
            }
            Running => {
                let p = (t / 1.5).fract();
                for (delay, size, opacity) in [(0.18, 0.10, 1.), (0.26, 0.05, 0.33)] {
                    let u = ((p - delay) / 0.55).clamp(0., 1.);
                    let distance = u.powf(2.6);
                    c.ball(
                        (0.76 * distance, -0.64 * distance),
                        size * (1. - 0.55 * distance) * f,
                        opacity * (1. - distance * distance) * f,
                    );
                }
                let ripple = ((p - 0.18) / 0.3).clamp(0., 1.);
                if ripple > 0. {
                    c.ring(
                        (0., 0.),
                        0.22 + 0.33 * ease(ripple),
                        0.,
                        1.,
                        f * (1. - ripple),
                    );
                }
            }
            Listening => {
                face.gaze = (0.09, -0.095 + 0.036 * (3.5 * t).sin());
                let nod = window(t % 2.6, 1.8, 2.18, 0.19);
                face.lift = 0.018 - 0.04 * nod;
                face.tilt = 0.14 + 0.025 * (0.5 * t).sin() + 0.035 * nod;
                face.blink = window(t % 4.4, 3.4, 3.7, 0.14);
            }
            Review => {
                let jump = (PI * ease((t - 0.14) / 0.84)).sin();
                face.lift = 0.095 * jump;
                face.squash = 0.045 * (TAU * t / 0.72).cos() * (1. - ease(t / 1.25));
                face.tilt = 0.16 * jump * (TAU * t).sin();
                face.blink = window(t, 0.89, 1.14, 0.1);
            }
            Failed => {
                let beat = t % 2.2;
                let shake = (42. * beat).sin() * (-5.5 * beat).exp();
                center = (0., 0.55);
                radius = 0.13;
                if f > 0.05 {
                    c.stroke(
                        (0.043 * shake, -0.63 * f),
                        (-0.01 * shake, 0.13 * f),
                        0.145 * f,
                        0.082 * f,
                    );
                }
            }
        }
        c.head(face, f, center, radius);
        c.finish()
    }
}

// A horizontal orbit viewed almost edge-on. The upper arc is closest.
// Draw the hub last so the lower dots disappear behind it.
fn orbit(canvas: &mut Canvas, seconds: f32, amount: f32) {
    for i in 0..5 {
        let angle = 1.7 * seconds + i as f32 * TAU / 5.;
        let (x, depth) = angle.sin_cos();
        let position = (0.59 * x, -0.248 * depth);
        let radius = 0.068 * (1. + depth.max(0.));
        let brightness = ((depth + 0.4) / 0.6).clamp(0.18, 1.);
        canvas.ball(position, radius * amount, brightness * amount);
    }
}

// The pen writes for 1.7 seconds then lifts clear of the page and returns.
// Use one curve for both the nib and its trail so the two always meet.
fn pen(canvas: &mut Canvas, seconds: f32, fold: f32) -> (f32, f32) {
    let t = seconds % 2.5;
    let lift = ease((t - 1.7) / 0.8);
    let stroke = |u: f32| {
        let wave = (24. * u).sin() * window(u, 0., 1., 0.08);
        (-0.47 + 1.02 * ease(u), 0.39 + 0.028 * wave)
    };
    let u = (t / 1.7).min(1.);
    let (x, y) = stroke(u);
    let tip = (x - 1.02 * lift, y - 0.18 * (PI * lift).sin());
    if fold > 0.6 {
        let erase = ((t - 1.7) / 0.55).clamp(0., 1.);
        for n in 0..=48 {
            let v = erase + (u - erase) * n as f32 / 48.;
            canvas.ball(stroke(v), 0.029 * fold, (1. - erase) * fold);
        }
    }
    let angle = (17. - 2. * (PI * lift).sin()).to_radians();
    let (dx, dy) = angle.sin_cos();
    let axis = |d: f32| (tip.0 + d * dx, tip.1 - d * dy);
    if fold > 0.05 {
        canvas.stroke(axis(0.51), axis(1.01), 0.135 * fold, 0.135 * fold);
        canvas.stroke(axis(0.035), axis(0.195), 0.034 * fold, 0.144 * fold);
    }
    axis(0.195)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client;
    use serde_json::{Value, json};

    fn groups(img: &Pixels) -> usize {
        // Count horizontally separated objects, ignoring vertical bounce.
        let (w, _) = img.size();
        let rgba = img.rgba();
        let mut previous = false;
        let mut count = 0;
        for x in 0..w as usize {
            let filled = rgba.chunks_exact(w as usize * 4).any(|r| r[4 * x + 3] > 0);
            if filled && !previous {
                count += 1;
            }
            previous = filled;
        }
        count
    }

    #[test]
    fn the_default_is_round_and_family_colours_survive_the_fold() {
        let base = Look::default();
        assert_eq!(base.colour.rgb(), 0xb49af9);
        assert_eq!(base.shape, Shape::Circle);
        let frame = |look, activity, ms| {
            Pose {
                look,
                ..Pose::new(activity, ms, 0., false)
            }
            .render()
            .rgba()
        };
        let rest = frame(base, Activity::Idle, 0);
        for y in 0..96 {
            for x in 0..96 {
                assert_eq!(rest[(96 * y + x) * 4 + 3], rest[(96 * x + y) * 4 + 3]);
            }
        }
        let blue = Look {
            shape: Shape::Egg,
            colour: Colour::Blue,
        };
        let other = Look {
            shape: Shape::Cloud,
            ..blue
        };
        assert!(frame(blue, Activity::Idle, 0) != frame(other, Activity::Idle, 0));
        assert!(frame(blue, Activity::Thinking, 600) == frame(other, Activity::Thinking, 600));
        assert!(frame(blue, Activity::Thinking, 600) != frame(base, Activity::Thinking, 600));
        assert!(frame(blue, Activity::Failed, 1500) == frame(base, Activity::Failed, 1500));
    }

    #[test]
    fn folded_bot_becomes_the_central_dot_at_both_sizes() {
        for large in [false, true] {
            let render = |activity, ms| Pose::new(activity, ms, 0., large).render();
            let idle = render(Activity::Idle, 0);
            let start = render(Activity::Thinking, 0);
            assert!(idle.rgba() == start.rgba());
            let dots = render(Activity::Thinking, 500);
            assert_eq!(groups(&dots), 3);
            let reply = render(Activity::Replying, 900);
            assert_eq!(groups(&reply), 5);
            let eyes = |p: &Pixels| {
                p.rgba()
                    .chunks_exact(4)
                    .filter(|px| px[..3] == [6, 15, 27])
                    .count()
            };
            assert!(eyes(&idle) > 0);
            assert_eq!(eyes(&dots), 0);
            assert_eq!(eyes(&reply), 0);
            assert!(eyes(&render(Activity::Thinking, 9700)) > 0);
        }
    }

    fn alpha(image: &Pixels, x: f32, y: f32) -> u8 {
        let width = image.size().0 as usize;
        let pixel = |v| ((1. + v) * width as f32 / 2.) as usize;
        image.rgba()[4 * (pixel(y) * width + pixel(x)) + 3]
    }

    #[test]
    fn orbit_has_a_bright_upper_arc_and_a_dim_lower_arc() {
        for large in [false, true] {
            for ms in (400..=4100).step_by(100) {
                let img = Pose::new(Activity::Delegating, ms, 0., large).render();
                assert_eq!(alpha(&img, 0., 0.), 255);
                for i in 0..5 {
                    let angle = ms as f32 * 0.0017 + i as f32 * TAU / 5.;
                    let x = 0.59 * angle.sin();
                    let y = -0.248 * angle.cos();
                    let value = alpha(&img, x, y);
                    assert!(value > 0, "missing satellite at {ms} ms");
                    if y < -0.12 {
                        assert_eq!(value, 255);
                    } else if y > 0.12 {
                        assert!(value < 90);
                    }
                }
                assert_eq!(alpha(&img, 0., -0.5), 0);
            }
            for ms in [4500, 5200, 6600] {
                let render = |activity| Pose::new(activity, ms, 0., large).render().rgba();
                assert!(render(Activity::Thinking) == render(Activity::Delegating));
            }
        }
    }

    #[test]
    fn failed_jobs_keep_a_tapered_stem_and_separate_dot() {
        for large in [false, true] {
            let img = Pose::new(Activity::from_status("Failed"), 1500, 0., large).render();
            assert!(alpha(&img, 0.11, -0.55) > 0);
            assert_eq!(alpha(&img, 0.11, 0.08), 0);
            assert!(alpha(&img, 0., 0.08) > 0);
            assert_eq!(alpha(&img, 0., 0.32), 0);
            assert!(alpha(&img, 0., 0.55) > 0);
        }
    }

    #[test]
    fn pen_touches_ink_then_lifts_for_the_return() {
        for large in [false, true] {
            let frame = |ms| Pose::new(Activity::Writing, ms, 0., large).render();
            let line = frame(1700);
            assert!(alpha(&line, -0.47, 0.39) > 0);
            assert!(alpha(&line, 0.55, 0.39) > 0);
            let lifted = frame(2300);
            assert_eq!(alpha(&lifted, -0.47, 0.39), 0);
            assert_eq!(alpha(&lifted, 0.55, 0.39), 0);
        }
    }

    #[test]
    fn checks_fill_clockwise_from_the_top_before_the_face_returns() {
        for large in [false, true] {
            let frame = |ms| Pose::new(Activity::Progress, ms, 0., large).render();
            let early = frame(700);
            assert_eq!(alpha(&early, 0., -0.68), 255);
            assert_eq!(alpha(&early, 0.68, 0.), 255);
            assert!(alpha(&early, -0.68, 0.) < 80);
            assert_eq!(alpha(&frame(2300), -0.68, 0.), 255);
            assert!(alpha(&frame(3200), 0.45, 0.45) > 0);
        }
    }

    #[test]
    fn every_activity_moves_and_has_a_visible_still_pose() {
        let motions = Motions::default();
        for status in [
            "Starting",
            "Working",
            "Searching",
            "Editing",
            "Running",
            "Testing",
            "Delegating",
            "Replying",
            "Approval",
            "Review",
            "Failed",
        ] {
            let job = Job {
                status: status.into(),
                ..Default::default()
            };
            let pose = motions.pose(None, Some(&job), false);
            assert_eq!(pose.ms, pose.activity.still());
            assert!(groups(&pose.render()) > 0, "empty {status}");
            let frame = |ms| Pose::new(pose.activity, ms, 0., false).render();
            assert!(frame(400).rgba() != frame(750).rgba(), "static {status}");
        }
        for status in ["Done", "Stopped"] {
            assert_eq!(Activity::from_status(status), Activity::Idle);
        }
    }

    #[test]
    fn streaming_and_refreshing_preserve_the_bead_and_the_animation_clock() {
        let mut s = State::default();
        let apply = |s: &mut State, value: Value| {
            assert!(client::apply(
                s,
                None,
                Ok(serde_json::from_value(value).unwrap())
            ));
        };
        apply(&mut s, json!({"Jobs":[{"ID":"a","Status":"Working"}]}));
        s.motions.0.get_mut("a").unwrap().since -= std::time::Duration::from_secs(1);
        apply(
            &mut s,
            json!({"Streams":[{"ID":"a","StreamID":"r","Stream":"one"}]}),
        );
        let replying = s.motions.0["a"];
        assert_eq!(replying.activity, Activity::Replying);
        assert_eq!(replying.initial_fold, 1.);
        apply(
            &mut s,
            json!({"Streams":[{"ID":"a","StreamID":"r","Stream":"one two"}]}),
        );
        apply(
            &mut s,
            json!({"Jobs":[{"ID":"b","Status":"Working"},{"ID":"a","Status":"Working","Stream":"one two"}]}),
        );
        assert_eq!(s.motions.0["a"].since, replying.since);
        assert_eq!(s.motions.0["b"].activity, Activity::Thinking);
        apply(&mut s, json!({"Jobs":[{"ID":"a","Status":"Review"}]}));
        assert_eq!(s.motions.0["a"].activity, Activity::Review);
    }
}
