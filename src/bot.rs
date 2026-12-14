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
            Self::Starting => ease((t - 0.85) / 0.32),
            Self::Thinking => 1. - window(t % 9., 7.1, 9., 0.34),
            Self::Searching => window(t % 5., 1.25, 5., 0.28),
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
            Self::Searching => 2240,
            Self::Writing => 1280,
            Self::Delegating => 650,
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
            } else if activity == Activity::Failed && elapsed >= 1100 {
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
        let mut front = [((0., 0.), 0., 0.); 5];
        match self.activity {
            Idle => {
                let look = window(t, 3.25, 5.75, 0.4);
                face.blink = window(t, 3.04, 3.28, 0.1).max(window(t, 5.76, 6., 0.1));
                face.gaze = (0.29 * look, -0.21 * look);
                face.tilt = -0.28 * look;
                face.lift = 0.025 * look;
            }
            Starting if t < 1.2 => {
                face.lift = 0.085 * (PI * ease(t / 0.74)).sin();
                face.squash = 0.055 * (TAU * t / 0.66).cos() * (1. - ease(t / 0.8));
                face.blink = 1. - ease(t / 0.32);
                for i in 0..10 {
                    let a = TAU * i as f32 / 10.;
                    let r = 0.42 + 0.55 * ease(t / 0.62);
                    c.ball((r * a.cos(), r * a.sin()), 0.06, 1. - ease(t / 0.94));
                }
            }
            Starting | Thinking if t % 9. < 3.2 => {
                // Three separate balls pass a wave from left to right.
                let spread = f * window(t % 9., 0., 3.2, 0.29);
                for i in -1..=1 {
                    let x = i as f32;
                    let wave = (TAU * t / 1.4 - x * 1.28).sin() * spread;
                    if i == 0 {
                        center.1 = -0.14 * wave;
                        radius += 0.015 * wave;
                    } else {
                        c.ball(
                            (x * 0.55 * spread, -0.14 * wave),
                            (0.17 + 0.021 * wave) * spread,
                            0.84 + 0.16 * wave,
                        );
                    }
                }
            }
            Starting | Thinking => {
                // A tilted orbit. Draw rear satellites before the core so
                // the nearer, brighter ones can pass in front of it.
                let p = t % 9.;
                let amount = window(p, 3.2, 7.25, 0.31) * f;
                for (i, near) in front.iter_mut().enumerate() {
                    let a = TAU * (t / 2.2 + i as f32 / 5.);
                    let (z, x) = a.sin_cos();
                    let position = (0.64 * x * amount, (0.24 * z - 0.15 * x) * amount);
                    let r = (0.09 + 0.036 * z) * amount;
                    let light = 0.78 + 0.22 * z;
                    if z < 0. {
                        c.ball(position, r, light)
                    } else {
                        *near = (position, r, light)
                    }
                }
                face.blink = window(p, 7.95, 8.19, 0.1);
                face.gaze = (0., 0.13);
                face.tilt = 0.095 * (2.8 * t).sin();
            }
            Searching => {
                let x = (TAU * t / 2.5).sin();
                face.gaze = (0.32 * x, -0.06);
                face.tilt = 0.16 * x;
                for i in 0..3 {
                    let phase = (t / 2. + i as f32 / 3.).fract();
                    c.ring((0., 0.), 0.2 + 0.72 * phase, 0., 1., (1. - phase) * f);
                }
            }
            Progress => {
                let a = TAU * t / 2.5;
                c.ring((0., 0.), 0.56, 0., 1., 0.33 * f);
                c.ring((0., 0.), 0.56, a - PI / 2., 0.39 - 0.205 * a.cos(), f);
                radius += 0.015 * a.sin();
            }
            Delegating => {
                // Grow the satellites in place as the face folds. Only the angle changes.
                let phase = (self.ms % 2500) as f32 / 2500.;
                let size = 0.1 * ease((f - 0.55) / 0.45);
                for i in 0..5 {
                    let (sin, cos) = (TAU * (phase + i as f32 / 5.)).sin_cos();
                    c.ball((0.64 * sin, -0.64 * cos), size, 1.);
                }
            }
            Replying => {
                for i in -2..=2 {
                    let x = i as f32;
                    let pulse = 0.5 + 0.5 * (TAU * t / 0.74 - 1.3 * x).sin();
                    if i == 0 {
                        radius = 0.16 + 0.07 * pulse;
                    } else {
                        c.ball(
                            (0.39 * x * f, 0.),
                            (0.064 + 0.081 * pulse) * f,
                            0.75 + 0.25 * pulse,
                        );
                    }
                }
            }
            Writing => {
                let p = (t / 2.5).fract();
                let u = ease(p / 0.72);
                let lift = ease((p - 0.72) / 0.28);
                let point = |x: f32| (-0.68 + 1.14 * x, 0.44 + 0.075 * (x * TAU * 2.35).sin());
                for i in 0..=(u * 32.) as usize {
                    let (x, y) = point(i as f32 / 32.);
                    c.ball((x, y), 0.035, (1. - lift) * f);
                }
                let (x, y) = point(u);
                center = (
                    x + 0.045 - 1.14 * lift,
                    y - 0.13 - 0.37 * (PI * lift).sin() - (y - 0.44) * lift,
                );
                radius = 0.148;
                let (x, y) = (center.0 * f, center.1 * f);
                if f > 0.04 {
                    c.stroke(
                        (x + 0.035 * f, y - 0.1 * f),
                        (x + 0.275 * f, y - 0.76 * f),
                        0.12 * f,
                    );
                }
            }
            Running => {
                let p = (t / 1.5).fract();
                let path = |x: f32| (0.61 * x, -0.49 * x - 0.13 * (PI * x).sin());
                for i in 0..6 {
                    let u = (p - 0.04 * i as f32) / 0.67;
                    if (0.0..1.).contains(&u) {
                        c.ball(
                            path(ease(u)),
                            (0.086 - 0.012 * i as f32) * f,
                            1. - i as f32 * 0.11,
                        );
                    }
                }
                let ripple = ease((p - 0.57) / 0.43);
                c.ring(
                    path(1.),
                    0.1 + 0.2 * ripple,
                    0.,
                    1.,
                    f * window(p, 0.56, 1., 0.16),
                );
            }
            Listening => {
                face.gaze = (0.09, -0.095 + 0.036 * (3.5 * t).sin());
                face.tilt = 0.17 + 0.044 * (2.4 * t).sin();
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
                let tilt = 0.19 * (t * 19.).sin() * (1. - ease(t / 1.1));
                center = (-tilt * 0.48, 0.47);
                radius = 0.165;
                c.stroke((-tilt * 0.14, 0.12), (tilt * 0.55, -0.55), 0.115);
            }
        }
        c.head(face, f, center, radius);
        for (pos, r, intensity) in front {
            c.ball(pos, r, intensity);
        }
        c.finish()
    }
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
            assert!(eyes(&render(Activity::Thinking, 7700)) > 0);
        }
    }

    #[test]
    fn delegation_keeps_five_satellites_on_a_circle() {
        for large in [false, true] {
            // Sample the full rotation, including the old spiral's collapse and reset.
            for ms in (300..=4100).step_by(100) {
                let img = Pose::new(Activity::Delegating, ms, 0., large).render();
                let side = img.size().0 as usize;
                let mid = side as f32 / 2.;
                let rgba = img.rgba();
                let opaque = |x: f32, y: f32| {
                    let pixel = |v| (mid * (1. + v)) as usize;
                    rgba[4 * (pixel(y) * side + pixel(x)) + 3] > 0
                };
                assert!(opaque(0., 0.));
                for i in 0..5 {
                    let angle = TAU * (ms as f32 / 2500. + i as f32 / 5.);
                    let (x, y) = (angle.sin(), -angle.cos());
                    assert!(opaque(0.64 * x, 0.64 * y), "missing dot {i} at {ms} ms");
                    assert!(!opaque(0.42 * x, 0.42 * y), "dot crossed the gap");
                }
            }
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
