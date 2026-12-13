//! Head-local height fields. Zero is the silhouette, and the square
//! root of the positive interior gives the depth for the ASCII shading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub(crate) enum Shape {
    Circle,
    Blob,
    Pebble,
    Bean,
    Egg,
    Squircle,
    Tablet,
    Capsule,
    Cylinder,
    Hex,
    Gem,
    Crystal,
    Wedge,
    Shield,
    Dome,
    Arch,
    Cloud,
    Teardrop,
    Leaf,
}

fn oval(x: f32, y: f32, rx: f32, ry: f32) -> f32 {
    1. - (x / rx).powi(2) - (y / ry).powi(2)
}

impl Shape {
    pub const ALL: [Self; 19] = [
        Self::Circle,
        Self::Blob,
        Self::Pebble,
        Self::Bean,
        Self::Egg,
        Self::Squircle,
        Self::Tablet,
        Self::Capsule,
        Self::Cylinder,
        Self::Hex,
        Self::Gem,
        Self::Crystal,
        Self::Wedge,
        Self::Shield,
        Self::Dome,
        Self::Arch,
        Self::Cloud,
        Self::Teardrop,
        Self::Leaf,
    ];

    pub fn depth(self, x: f32, y: f32) -> f32 {
        let (ax, ay) = (x.abs(), y.abs());
        match self {
            // Compensate for the head's unequal axes for a true sphere at rest.
            Self::Circle => oval(x, y, 0.835 / 0.72, 0.835 / 0.885),
            Self::Blob => {
                // Three soft lobes with one low, broad cheek.
                oval(x + 0.07, y + 0.27, 0.87, 0.63)
                    .max(oval(x - 0.40, y - 0.13, 0.71, 0.65))
                    .max(oval(x + 0.43, y - 0.16, 0.68, 0.58))
            }
            Self::Pebble => oval(x, y + 0.15 * x, 1.15, 0.72),
            Self::Bean => {
                let bend = 0.15 - 0.88 * y * y;
                oval(x - bend, y, 0.96, 0.91)
            }
            Self::Egg => oval(x, y, 1. + 0.165 * y, 1.),
            Self::Squircle => 1. - x.powi(4) - (y / 0.82).powi(4),
            Self::Tablet => {
                let bevel = oval((ax - 0.87).max(0.), (ay - 0.4).max(0.), 0.29, 0.24);
                bevel * (1. - 0.30 * x * x - 0.60 * y * y).max(0.3)
            }
            Self::Capsule => oval(x, (ay - 0.31).max(0.), 0.84, 0.68),
            Self::Cylinder => {
                let body = oval(x, (ay - 0.73).max(0.), 0.91, 0.22);
                let cap = oval(x, y + 0.73, 0.91, 0.22);
                body * (1. - 0.24 * cap.max(0.))
            }
            Self::Hex => 1. - (0.85 * ax + 0.60 * ay).max(ay / 0.81).powi(2),
            Self::Gem => {
                1. - (1.04 * ax + y)
                    .max(0.71 * ax - 0.68 * y)
                    .max(-y / 0.75)
                    .powi(2)
            }
            Self::Crystal => 1. - (ax / 0.88).max(ay + 0.46 * ax).powi(2),
            Self::Wedge => {
                let taper = 1. - 0.39 * y.clamp(-1., 1.);
                1. - (x / taper).powi(4) - (y / 0.77).powi(4)
            }
            Self::Shield => {
                let top = -y / 0.85 + 0.18 * ax;
                let point = y + 0.43 * ax + 0.30 * x * x;
                1. - top.max(point).max(ax / 0.96).powi(2)
            }
            Self::Dome => oval(x, y - 0.22, 1.13, 1.07).min(1. - (y.max(0.) / 0.61).powi(6)),
            Self::Arch => {
                oval(x, (y + 0.23).min(0.), 0.87, 0.72).min(1. - (y.max(0.) / 0.8).powi(6))
            }
            Self::Cloud => oval(x + 0.12, y + 0.25, 0.59, 0.51)
                .max(oval(x + 0.67, y - 0.03, 0.50, 0.46))
                .max(oval(x - 0.62, y + 0.04, 0.56, 0.53))
                .max(oval(x, y - 0.28, 0.63, 0.43)),
            Self::Teardrop => {
                if y < 0. {
                    1. - (ax / 1.03 + 0.60 * y * y).powi(2) - 0.64 * y * y
                } else {
                    oval(x, y, 1.03, 0.87)
                }
            }
            Self::Leaf => {
                let along = (x - 1.23 * y) * 0.5;
                let across = (x + 1.23 * y) * 0.5;
                1. - (along / 1.02).powi(2) - (across / 0.96).powi(2) - 1.05 * across.abs()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Shape;
    use std::collections::HashSet;

    #[test]
    fn distinct_silhouettes_even_at_worker_size() {
        let mut seen = HashSet::new();
        for shape in Shape::ALL {
            let mut mask = Vec::new();
            for row in -12..12 {
                for col in -12..12 {
                    let x = (col as f32 + 0.5) / (12. * 0.72);
                    let y = (row as f32 + 0.5) / (12. * 0.885);
                    let depth = shape.depth(x, y);
                    assert!(depth.is_finite() && depth <= 1.);
                    mask.push(depth >= 0.);
                }
            }
            assert!(seen.insert(mask), "duplicate {shape:?} silhouette");
        }
    }

    #[test]
    fn eyes_remain_on_the_face_during_glances() {
        for shape in Shape::ALL {
            for (x, y) in [
                (0., 0.),
                (-0.37, 0.17),
                (0.37, 0.17),
                (-0.75, -0.12),
                (0.75, -0.12),
                (0.67, -0.43),
            ] {
                assert!(shape.depth(x, y) > 0., "{shape:?} at {x}, {y}");
            }
        }
    }
}
