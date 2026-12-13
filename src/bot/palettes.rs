//! The colour stays with the bot as its face folds into a bead.
//! All five lighting stops are straight sRGB on the renderer's 0–255 scale.

type Rgb = [f32; 3];

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub base: Rgb,
    pub shade: Rgb,
    pub rim: Rgb,
    pub highlight: Rgb,
    pub ink: Rgb,
}

impl Palette {
    fn swatch(base: u32, shade: u32, rim: u32, highlight: u32, ink: u32) -> Self {
        let rgb = |hex: u32| [16, 8, 0].map(|shift| ((hex >> shift) & 255u32) as f32);
        Self {
            base: rgb(base),
            shade: rgb(shade),
            rim: rgb(rim),
            highlight: rgb(highlight),
            ink: rgb(ink),
        }
    }

    fn at_hue(degrees: u16) -> Self {
        // One trip around the RGB wheel. Lift the darker blues and purples
        // so their tiny satellites stay legible against the dark board.
        let h = (degrees % 360) as f32 / 60.;
        let rgb = [0., 4., 2.].map(|offset| (((h + offset) % 6. - 3.).abs() - 1.).clamp(0., 1.));
        let lift = (1. - rgb[1]) * (0.5 + 0.5 * rgb[2]);
        let tone = |low: f32, high: f32| rgb.map(|channel| low + (high - low) * channel);
        Self {
            base: tone(40. + 59. * lift, 226. + 29. * lift),
            shade: tone(11. + 24. * lift, 111. + 36. * lift),
            rim: tone(99. + 35. * lift, 255.),
            highlight: tone(198., 255.),
            ink: tone(226., 255.),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, serde::Serialize, serde::Deserialize)]
pub(crate) enum Colour {
    Agentry,
    Black,
    Brown,
    Red,
    Orange,
    Yellow,
    Green,
    Cyan,
    Blue,
    Violet,
    Magenta,
    Grey,
    Hue(u16),
}

impl Colour {
    pub const NAMED: [Self; 12] = [
        Self::Agentry,
        Self::Black,
        Self::Brown,
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Cyan,
        Self::Blue,
        Self::Violet,
        Self::Magenta,
        Self::Grey,
    ];

    pub fn hue(self) -> Option<u16> {
        use Colour::*;
        Some(match self {
            Agentry => 256,
            Black | Grey => return None,
            Brown => 28,
            Red => 357,
            Orange => 24,
            Yellow => 43,
            Green => 151,
            Cyan => 179,
            Blue => 211,
            Violet => 262,
            Magenta => 332,
            Hue(h) => h % 360,
        })
    }

    pub fn name(self) -> String {
        match self {
            Self::Agentry => "Agentry purple".into(),
            Self::Hue(_) => "Automatic".into(),
            _ => format!("{self:?}"),
        }
    }

    pub fn rgb(self) -> u32 {
        let [r, g, b] = self.palette().base.map(|v| v.round() as u32);
        r << 16 | g << 8 | b
    }

    pub(super) fn palette(self) -> Palette {
        use Colour::*;
        match self {
            Agentry => Palette::swatch(0xb49af9, 0x5436a5, 0xcfbaff, 0xf1e7ff, 0xf8f1ff),
            // The charcoal swatch keeps a light rim around its darkest cells.
            Black => Palette::swatch(0x494d56, 0x1b1d25, 0x989fad, 0xb8c0cc, 0xe5e9ef),
            Brown => Palette::swatch(0xb78050, 0x603223, 0xd89a66, 0xffdcaf, 0xffebd6),
            Red => Palette::swatch(0xff555d, 0x821c35, 0xff9792, 0xffcaca, 0xffe3df),
            Orange => Palette::swatch(0xff7c22, 0xac360b, 0xffae60, 0xffd698, 0xffefda),
            Yellow => Palette::swatch(0xffc22d, 0xb16a06, 0xffdc63, 0xffefa4, 0xfff9cf),
            Green => Palette::swatch(0x1cd17a, 0x04654c, 0x65efa2, 0xb9ffda, 0xe3ffef),
            Cyan => Palette::swatch(0x24cecc, 0x08637c, 0x6fe6ec, 0xc8fff9, 0xe2ffff),
            Blue => Palette::swatch(0x2991ff, 0x08409c, 0x58baff, 0xc8ebff, 0xdef5ff),
            Violet => Palette::swatch(0xab7bff, 0x5226a2, 0xc290ff, 0xe7d4ff, 0xf4e7ff),
            Magenta => Palette::swatch(0xff5ea8, 0x932061, 0xff8aca, 0xffcae1, 0xffe0f0),
            Grey => Palette::swatch(0xaaaeb6, 0x545865, 0xcbd0d7, 0xe8ecf3, 0xf8faff),
            Hue(h) => Palette::at_hue(h),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn named_swatches_are_distinct_and_preserve_the_original_blue() {
        let bases = Colour::NAMED.map(|colour| colour.palette().base.map(|v| v as u8));
        assert_eq!(HashSet::from(bases).len(), Colour::NAMED.len());
        assert_eq!(Colour::Blue.palette().base, [41., 145., 255.]);
        assert_eq!(Colour::Red.palette().base, [255., 85., 93.]);
        assert_eq!(Colour::Grey.hue(), None);
        assert_eq!(Colour::Black.hue(), None);
    }

    #[test]
    fn hue_wraps_and_all_lighting_stops_stay_in_gamut() {
        assert_eq!(Colour::Hue(361).hue(), Some(1));
        assert_eq!(
            Colour::Hue(360).palette().base,
            Colour::Hue(0).palette().base
        );
        for colour in Colour::NAMED.into_iter().chain((0..360).map(Colour::Hue)) {
            let p = colour.palette();
            for rgb in [p.shade, p.base, p.rim, p.highlight, p.ink] {
                assert!(rgb.iter().all(|v| (0.0..=255.0).contains(v)), "{colour:?}");
            }
            assert!(p.shade.iter().sum::<f32>() < p.base.iter().sum::<f32>());
        }
    }
}
