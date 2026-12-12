//! Orthographic height-field shading in a monospaced character grid. The eyes
//! occupy negative space so the expression survives a very small point size.
use rune::{Color, El, TextStyle, text};
pub fn face(seed: usize, tick: usize, state: &str, large: bool, color: Color) -> El {
    let w: usize = if large { 33 } else { 13 };
    let h = if large { 17 } else { 7 };
    let blink = (tick + seed * 3) % 13 == 8;
    let waiting = matches!(state, "Approval" | "Needs you" | "Failed");
    let look = if waiting {
        0.
    } else {
        [0., 0., 0.08, 0.08, 0., -0.08][(tick / 2 + seed) % 6]
    };
    let mut lines = Vec::new();
    let p = [2.15_f32, 3.4, 2.6][seed % 3];
    for row in 0..h {
        let y = (2. * (row as f32 + 0.5) / h as f32) - 1.;
        let mut line = String::new();
        for col in 0..w {
            let mut x = (2. * (col as f32 + 0.5) / w as f32) - 1.;
            if seed % 3 == 2 {
                x *= 1. - y * 0.25
            }
            let z = 1. - x.abs().powf(p) - y.abs().powf(p);
            let mut glyph = ' ';
            if z > 0. {
                let v = (0.59 * z.sqrt() + 0.24 - 0.27 * y - (0.24 + look) * x).clamp(0., 1.);
                glyph = ['·', ':', '+', '*', '%', '▒', '▓', '█', '█'][(v * 8.).round() as usize];
                let dx = ((x - look).abs() - 0.33).abs();
                let eye = if blink {
                    y.abs() < 0.085 && dx < 0.17
                } else {
                    (y + 0.1).abs() < if waiting { 0.32 } else { 0.21 } && dx < 0.13
                };
                let mouth = match state {
                    "Failed" => (y - 0.32 - x * x * 1.6).abs() < 0.08 && x.abs() < 0.29,
                    "Review" | "Done" => {
                        // One step at each corner. Leave at least one solid row below the eyes.
                        let offset = col.abs_diff(w / 2);
                        if large {
                            (row == 11 && (3..=4).contains(&offset)) || (row == 12 && offset <= 2)
                        } else {
                            row == 5 && offset <= 1
                        }
                    }
                    "Needs you" | "Approval" => x.abs() < 0.09 && (y - 0.44).abs() < 0.16,
                    _ => x.abs() < 0.19 && (y - 0.32).abs() < 0.08,
                };
                if eye || mouth {
                    glyph = ' '
                }
            }
            line.push(glyph);
        }
        lines.push(line);
    }
    let size = if large { 10.5 } else { 6.2 };
    text(lines.join("\n"))
        .font(TextStyle::new(size, 650.).mono().lh(size * 1.03))
        .color(color)
        .size(
            if large { 222. } else { 55. },
            if large { 188. } else { 47. },
        )
}
