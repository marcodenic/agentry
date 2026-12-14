//! Project the bot onto a grid of 5×7 glyphs. Light and glyph density
//! are sampled once per cell. Only the silhouette and eyes cut across cells.
use super::{Look, Shape, palettes::Palette};
use rune::Pixels;

type Rgb = [f32; 3];
type Point = (f32, f32);

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

// Dark to light. Leave one pixel of tracking for each 6×8 cell.
const GLYPHS: [[u8; 7]; 15] = [
    [0, 0, 0, 0, 0, 6, 6],        // .
    [0, 6, 6, 0, 6, 6, 0],        // :
    [0, 0, 0, 31, 0, 0, 0],       // -
    [0, 4, 4, 31, 4, 4, 0],       // +
    [0, 0, 31, 0, 31, 0, 0],      // =
    [0, 0, 17, 10, 4, 10, 17],    // x
    [0, 0, 14, 17, 17, 17, 14],   // o
    [0, 21, 14, 31, 14, 21, 0],   // *
    [25, 25, 2, 4, 8, 19, 19],    // %
    [14, 17, 17, 14, 17, 17, 14], // 8
    [10, 10, 31, 10, 31, 10, 10], // #
    [17, 27, 31, 21, 17, 17, 17], // M
    [14, 17, 23, 21, 23, 16, 15], // @
    [17, 17, 17, 21, 31, 27, 17], // W
    [30, 17, 17, 30, 17, 17, 30], // B
];

#[derive(Default, Clone, Copy)]
pub(super) struct Head {
    pub gaze: Point,
    pub tilt: f32,
    pub blink: f32,
    pub lift: f32,
    pub squash: f32,
}

pub(super) struct Canvas {
    side: usize,
    pixels: Vec<u8>,
    palette: Palette,
    shape: Shape,
}

impl Canvas {
    pub fn new(large: bool, look: Look) -> Self {
        Self::with_size(if large { 384 } else { 96 }, look)
    }

    pub fn for_icon() -> Self {
        let mut canvas = Self::with_size(960, Look::default());
        canvas.palette.base = [147., 90., 255.];
        canvas.palette.shade = [73., 29., 180.];
        canvas
    }

    fn with_size(side: usize, look: Look) -> Self {
        Self {
            side,
            pixels: vec![0; 4 * side * side],
            palette: look.colour.palette(),
            shape: look.shape,
        }
    }

    pub fn finish(self) -> Pixels {
        Pixels::from_rgba(self.side as u32, self.side as u32, self.pixels)
    }

    // All choreography uses a square from -1 to 1, positive y downwards.
    // Walk only the cells covered by the object, including partial edge cells.
    fn paint(
        &mut self,
        (cx, cy): Point,
        radius: f32,
        intensity: f32,
        sample: impl Fn(f32, f32) -> f32,
        eye: impl Fn(f32, f32) -> bool,
    ) {
        if radius < 0.01 || intensity < 0.02 {
            return;
        }
        let alpha = (255. * intensity) as u8;
        let half = self.side as f32 * 0.5;
        let s = if self.side > 96 && radius > 0.34 {
            (self.side / 192) as i32
        } else {
            1
        };
        let (w, h) = (6 * s, 8 * s);
        let (ox, oy) = (
            (half * (1. + cx)).round() as i32,
            (half * (1. + cy)).round() as i32,
        );
        let cells = |step| ((radius * half / step as f32).ceil() as i32).max(1);
        for row in -cells(h)..cells(h) {
            for col in -cells(w)..cells(w) {
                let (left, top) = (col * w, row * h);
                let (x, y) = ((left + w / 2) as f32 / half, (top + h / 2) as f32 / half);
                let depth = sample(x, y);
                let (nx, ny, z) = (x / radius, y / radius, depth.max(0.).sqrt());
                let light = (0.23 + 0.58 * z - 0.29 * nx - 0.37 * ny).clamp(0., 1.);
                let highlight = (1. - 6. * (nx + 0.32).powi(2) - 7. * (ny + 0.48).powi(2)).max(0.);
                let edge = (1. - z).powi(3);
                let tint = mix(self.palette.shade, self.palette.base, 0.26 + 0.74 * light);
                let tint = mix(
                    tint,
                    self.palette.highlight,
                    0.22 * light.powi(5) + 0.34 * highlight * highlight,
                );
                let tint = mix(tint, self.palette.rim, 0.58 * edge);
                let ink = mix(tint, self.palette.ink, 0.18 + 0.14 * light);
                let solid = if self.side == 96 || self.side == 960 || radius < 0.13 {
                    0.84
                } else {
                    0.51
                };
                let rgb = |color: Rgb| color.map(|v| v as u8);
                let paper = rgb(mix([11., 18., 34.], tint, solid));
                let ink = rgb(ink);
                let dither =
                    ((col * 71 + row * 109 + row * col * 13).rem_euclid(19) - 9) as f32 / 6.;
                let glyph = GLYPHS[(light * 14. + dither).round().clamp(0., 14.) as usize];
                for j in 0..h {
                    let py = oy + top + j;
                    if !(0..self.side as i32).contains(&py) {
                        continue;
                    }
                    let bits = glyph.get((j / s) as usize).copied().unwrap_or_default();
                    let v = (top as f32 + j as f32 + 0.5) / half;
                    for i in 0..w {
                        let px = ox + left + i;
                        if !(0..self.side as i32).contains(&px) {
                            continue;
                        }
                        let u = (left as f32 + i as f32 + 0.5) / half;
                        if sample(u, v) < 0. {
                            continue;
                        }
                        let color = if eye(u, v) {
                            [6, 15, 27]
                        } else if bits & (16 >> (i / s)) != 0 {
                            ink
                        } else {
                            paper
                        };
                        let index = 4 * (py as usize * self.side + px as usize);
                        self.pixels[index..index + 3].copy_from_slice(&color);
                        self.pixels[index + 3] = alpha;
                    }
                }
            }
        }
    }

    pub fn ball(&mut self, center: Point, r: f32, intensity: f32) {
        self.paint(
            center,
            r,
            intensity,
            |x, y| 1. - (x * x + y * y) / (r * r),
            |_, _| false,
        )
    }

    // One continuous surface from the resting bot (fold=0) to the
    // central bead (fold=1). Tilt the eyes with the head as it turns.
    pub fn head(&mut self, face: Head, fold: f32, target: Point, radius: f32) {
        if fold >= 1. {
            self.ball(target, radius, 1.);
            return;
        }
        let open = 1. - fold;
        let center = (target.0 * fold, target.1 * fold - face.lift * open);
        let rx = radius * fold + (0.72 + face.squash) * open;
        let ry = radius * fold + (0.885 - face.squash) * open;
        let (sin, cos) = (face.tilt * open).sin_cos();
        let local = |x: f32, y: f32| (x * cos + y * sin, y * cos - x * sin);
        let shape = self.shape;
        let surface = |x, y| {
            let (u, v) = local(x, y);
            let (nx, ny) = (u / rx, v / ry);
            // Blend depth as the axes converge so corners round into the bead.
            open * shape.depth(nx, ny) + fold * (1. - nx * nx - ny * ny)
        };
        // The pair foreshortens together as the gaze turns away.
        let scale = 1. - 1.65 * face.gaze.0.powi(2);
        let eyes = |x, y| {
            let (u, v) = local(x, y);
            let dx = ((u - face.gaze.0 * open).abs() / scale - 0.175 * open).abs();
            let dy = (v - (face.gaze.1 - 0.015) * open).abs();
            let width = 0.092 * open * open;
            let height = width * (2.12 - 1.89 * face.blink);
            let rounded = width.min(height);
            (dx - width + rounded).max(0.).powi(2) + (dy - height + rounded).max(0.).powi(2)
                < rounded * rounded
        };
        self.paint(center, ry.max(rx) + 0.04 * open, 1., surface, eyes);
    }

    // A rounded segment with independently sized ends for the nib and alert stem.
    pub fn stroke(&mut self, a: Point, b: Point, start: f32, end: f32) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy);
        if len < 0.001 {
            return;
        }
        self.paint(
            ((a.0 + b.0) / 2., (a.1 + b.1) / 2.),
            len * 0.5 + start.max(end),
            1.,
            |x, y| {
                let t = ((x * dx + y * dy) / (len * len)).clamp(-0.5, 0.5);
                let r = start + (end - start) * (t + 0.5);
                1. - ((x - dx * t).powi(2) + (y - dy * t).powi(2)) / (r * r)
            },
            |_, _| false,
        )
    }

    // Broken rings read as individual marks even on the compact board.
    pub fn ring(&mut self, center: Point, r: f32, start: f32, fraction: f32, intensity: f32) {
        let n = (r * if self.side > 96 { 76. } else { 45. }).ceil() as i32;
        for i in 0..(n as f32 * fraction).round() as i32 {
            let a = start + std::f32::consts::TAU * i as f32 / n as f32;
            let p = (center.0 + r * a.cos(), center.1 + r * a.sin());
            self.ball(p, if self.side > 96 { 0.029 } else { 0.043 }, intensity);
        }
    }
}
