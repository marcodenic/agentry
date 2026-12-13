//! Appearance belongs to a project folder. Multiple jobs in the same
//! project keep the same face even as the board changes order.
use super::{Colour, Shape};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Look {
    pub shape: Shape,
    pub colour: Colour,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            shape: Shape::Circle,
            colour: Colour::Agentry,
        }
    }
}

fn distance(a: u16, b: u16) -> u16 {
    let delta = a.abs_diff(b);
    delta.min(360 - delta)
}

impl Look {
    pub fn worker(self, index: usize) -> Self {
        // Claude workers have stable slots within a team. Keep their colours
        // apart from the lead and one another, even when a sibling finishes.
        use Colour::*;
        let options = [Cyan, Violet, Yellow, Blue, Magenta, Green, Orange];
        let candidates = options.into_iter().filter(|c| {
            self.colour
                .hue()
                .is_none_or(|h| distance(h, c.hue().unwrap()) >= 38)
        });
        let colour = candidates.cycle().nth(index).unwrap_or(Cyan);
        Self { colour, ..self }
    }
}

#[derive(Default)]
pub(crate) struct Roster {
    automatic: HashMap<String, Look>,
    pub custom: HashMap<String, Look>,
}

impl Roster {
    pub fn automatic(&self, path: &str) -> Look {
        self.automatic.get(path).copied().unwrap_or_default()
    }

    pub fn get(&self, path: &str) -> Look {
        self.custom
            .get(path)
            .copied()
            .unwrap_or_else(|| self.automatic(path))
    }

    pub fn set(&mut self, path: String, look: Look) {
        if look == self.automatic(&path) {
            self.custom.remove(&path);
        } else {
            self.custom.insert(path, look);
        }
    }

    pub fn register(&mut self, projects: &[String]) {
        // The service returns newest first (including after a restart).
        // Replaying additions oldest first keeps earlier projects unchanged.
        for path in projects.iter().rev() {
            if !self.automatic.contains_key(path) {
                let look = if self.automatic.is_empty() {
                    Look::default()
                } else {
                    self.next(path)
                };
                self.automatic.insert(path.clone(), look);
            }
        }
    }

    fn next(&self, path: &str) -> Look {
        // Use a fixed hash so the same folders get the same identities next launch.
        let hash = path.bytes().fold(2166136261_u32, |v, b| {
            (v ^ u32::from(b)).wrapping_mul(16777619)
        });
        let pivot = hash as usize % Shape::ALL.len();
        let shape = Shape::ALL
            .iter()
            .cycle()
            .skip(pivot)
            .take(Shape::ALL.len())
            .find(|&&shape| !self.automatic.values().any(|v| v.shape == shape))
            .copied()
            .unwrap_or(Shape::ALL[pivot]);
        let mut hue = ((hash >> 12) % 360) as u16;
        let mut hues: Vec<_> = self
            .automatic
            .values()
            .filter_map(|v| v.colour.hue())
            .collect();
        if hues.iter().any(|&h| distance(h, hue) < 45) {
            // Split the widest remaining gap, including the one crossing 0°.
            hues.sort_unstable();
            hues.push(hues[0] + 360);
            let gap = hues
                .windows(2)
                .max_by_key(|pair| pair[1] - pair[0])
                .unwrap();
            hue = ((gap[0] + gap[1]) / 2) % 360;
        }
        Look {
            shape,
            colour: Colour::Hue(hue),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    #[test]
    fn stable_across_additions_restarts_and_folder_name_collisions() {
        let mut roster = Roster::default();
        let mut paths = Vec::new();
        let mut shapes = HashSet::new();
        let mut hues = Vec::new();
        for i in 0..Shape::ALL.len() {
            let path = format!("/repos/{i}/project");
            paths.insert(0, path.clone());
            roster.register(&paths);
            let look = roster.get(&path);
            if i == 0 {
                assert_eq!(look, Look::default());
            }
            assert!(shapes.insert(look.shape));
            let hue = look.colour.hue().unwrap();
            if i < 4 {
                assert!(hues.iter().all(|&h| distance(h, hue) >= 45));
            }
            hues.push(hue);
        }
        let mut restart = Roster::default();
        restart.register(&paths);
        assert_eq!(roster.automatic, restart.automatic);
    }
    #[test]
    fn siblings_share_a_shape_but_have_distinct_colours() {
        for colour in Colour::NAMED.into_iter().chain((0..360).map(Colour::Hue)) {
            let lead = Look {
                shape: Shape::Leaf,
                colour,
            };
            let mut seen = HashSet::from([colour]);
            for i in 0..3 {
                let worker = lead.worker(i);
                assert_eq!(worker.shape, lead.shape);
                assert!(seen.insert(worker.colour));
                if let Some(h) = colour.hue() {
                    assert!(distance(worker.colour.hue().unwrap(), h) >= 38);
                }
            }
        }
    }
    #[test]
    fn only_manual_choices_need_saving() {
        let mut roster = Roster::default();
        let path = "/Projects/muse";
        roster.register(&[path.into()]);
        let look = Look {
            shape: Shape::Leaf,
            colour: Colour::Brown,
        };
        roster.set(path.into(), look);
        let saved = serde_json::to_string(&roster.custom).unwrap();
        let mut reopened = Roster::default();
        reopened.custom = serde_json::from_str(&saved).unwrap();
        reopened.register(&[path.into()]);
        assert_eq!(reopened.get(path), look);
        reopened.set(path.into(), reopened.automatic(path));
        assert!(reopened.custom.is_empty());
        assert_eq!(reopened.get(path), Look::default());
    }
}
