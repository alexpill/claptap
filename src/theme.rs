use std::collections::BTreeMap;
use std::str::FromStr;

use ratatui::style::{Color, Style};
use serde::Deserialize;

/// Every color the UI draws with.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// Painted behind everything; `Reset` keeps the terminal's own background.
    pub background: Color,
    /// Correctly typed text and plain values.
    pub text: Color,
    /// Titles, current choices, the wpm line, the `INSERT` badge.
    pub accent: Color,
    /// Borders, labels, text still to type.
    pub dim: Color,
    pub error: Color,
    /// Normal mode (option bar focused): far from the accent.
    pub normal: Color,
    /// Text drawn on top of accent, normal and finger colors.
    pub on_color: Color,
    /// Key labels on the keyboard.
    pub key: Color,
    /// Background of the next key to press.
    pub target: Color,
    /// (vivid, dim) per finger kind: pinky, ring, middle, index, thumb.
    pub fingers: [(Color, Color); 5],
}

/// Built-in theme names, in the order a picker shows them.
pub const BUILT_IN: &[&str] = &[
    "terminal",
    "gruvbox",
    "catppuccin",
    "catppuccin-latte",
    "nord",
    "tokyonight",
    "dracula",
];

/// How many colors the terminal can show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Colors {
    /// `NO_COLOR` set: none; `COLORTERM=truecolor|24bit`: truecolor; otherwise 256.
    #[default]
    Auto,
    Truecolor,
    #[serde(rename = "256")]
    Indexed,
    None,
}

impl Colors {
    pub const ALL: [Colors; 4] = [Colors::Auto, Colors::Truecolor, Colors::Indexed, Colors::None];

    /// The config file spelling.
    pub fn name(self) -> &'static str {
        match self {
            Colors::Auto => "auto",
            Colors::Truecolor => "truecolor",
            Colors::Indexed => "256",
            Colors::None => "none",
        }
    }

    pub fn detect(self, no_color: Option<&str>, colorterm: Option<&str>) -> Colors {
        match self {
            Colors::Auto if no_color.is_some_and(|v| !v.is_empty()) => Colors::None,
            Colors::Auto if matches!(colorterm, Some("truecolor" | "24bit")) => Colors::Truecolor,
            Colors::Auto => Colors::Indexed,
            other => other,
        }
    }
}

/// A user theme from `[themes.<name>]` in the config: every color optional, the rest from `base`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct ThemeSpec {
    pub base: Option<String>,
    pub background: Option<String>,
    pub text: Option<String>,
    pub accent: Option<String>,
    pub dim: Option<String>,
    pub error: Option<String>,
    pub normal: Option<String>,
    pub on_color: Option<String>,
    pub key: Option<String>,
    pub target: Option<String>,
    /// Vivid colors for pinky, ring, middle, index, thumb; the dim ones are mixed with the background.
    pub fingers: Option<Vec<String>>,
}

fn rgb(hex: u32) -> Color {
    Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// `amount` of `a` over `b` (0.0 = b, 1.0 = a). Non-RGB colors can't be mixed: `a` is kept.
fn mix(a: Color, b: Color, amount: f32) -> Color {
    let b = match b {
        Color::Reset => Color::Rgb(0, 0, 0),
        b => b,
    };
    match (a, b) {
        (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => {
            let m = |x: u8, y: u8| (x as f32 * amount + y as f32 * (1.0 - amount)).round() as u8;
            Color::Rgb(m(r1, r2), m(g1, g2), m(b1, b2))
        }
        _ => a,
    }
}

/// Finger zones from vivid colors: the dim tint is the vivid one faded into the background.
fn fingers(vivid: [Color; 5], background: Color) -> [(Color, Color); 5] {
    vivid.map(|v| (v, mix(v, background, 0.3)))
}

/// A palette from a color scheme: background, text, accent, dim, error, normal, then
/// pinky (purple), ring (blue), middle (green), index (yellow), thumb (text).
fn palette(c: [u32; 10]) -> Theme {
    let background = rgb(c[0]);
    let text = rgb(c[1]);
    Theme {
        background,
        text,
        accent: rgb(c[2]),
        dim: rgb(c[3]),
        error: rgb(c[4]),
        normal: rgb(c[5]),
        on_color: background,
        key: text,
        target: text,
        fingers: fingers([rgb(c[6]), rgb(c[7]), rgb(c[8]), rgb(c[9]), text], background),
    }
}

impl Theme {
    /// The terminal's own colors: ANSI for text so it follows the terminal theme,
    /// 256-color palette for the orange and the finger zones.
    pub fn terminal() -> Theme {
        let pair = |v, d| (Color::Indexed(v), Color::Indexed(d));
        Theme {
            background: Color::Reset,
            text: Color::Reset,
            accent: Color::Cyan,
            dim: Color::DarkGray,
            error: Color::Red,
            normal: Color::Indexed(208),
            on_color: Color::Indexed(16),
            key: Color::Indexed(252),
            target: Color::Indexed(231),
            fingers: [
                pair(170, 53),
                pair(75, 24),
                pair(114, 22),
                pair(221, 58),
                pair(250, 238),
            ],
        }
    }

    // Palettes from each scheme's published colors (all MIT-licensed projects).
    pub fn built_in(name: &str) -> Option<Theme> {
        Some(match name {
            "terminal" => Theme::terminal(),
            "gruvbox" => palette([
                0x282828, 0xebdbb2, 0x8ec07c, 0x928374, 0xfb4934, 0xfe8019, 0xd3869b, 0x83a598, 0xb8bb26,
                0xfabd2f,
            ]),
            "catppuccin" => palette([
                0x1e1e2e, 0xcdd6f4, 0x89b4fa, 0x7f849c, 0xf38ba8, 0xfab387, 0xcba6f7, 0x89b4fa, 0xa6e3a1,
                0xf9e2af,
            ]),
            "catppuccin-latte" => palette([
                0xeff1f5, 0x4c4f69, 0x1e66f5, 0x8c8fa1, 0xd20f39, 0xfe640b, 0x8839ef, 0x1e66f5, 0x40a02b,
                0xdf8e1d,
            ]),
            "nord" => palette([
                0x2e3440, 0xeceff4, 0x88c0d0, 0x7b88a1, 0xbf616a, 0xd08770, 0xb48ead, 0x81a1c1, 0xa3be8c,
                0xebcb8b,
            ]),
            "tokyonight" => palette([
                0x1a1b26, 0xc0caf5, 0x7aa2f7, 0x737aa2, 0xf7768e, 0xff9e64, 0xbb9af7, 0x7aa2f7, 0x9ece6a,
                0xe0af68,
            ]),
            "dracula" => palette([
                0x282a36, 0xf8f8f2, 0x8be9fd, 0x6272a4, 0xff5555, 0xffb86c, 0xff79c6, 0xbd93f9, 0x50fa7b,
                0xf1fa8c,
            ]),
            _ => return None,
        })
    }

    /// A built-in theme or one of `user`; user themes win over built-in ones of the same name.
    pub fn resolve(name: &str, user: &BTreeMap<String, ThemeSpec>) -> Result<Theme, String> {
        let unknown = || {
            let names: Vec<&str> = BUILT_IN
                .iter()
                .copied()
                .chain(user.keys().map(String::as_str))
                .collect();
            format!("unknown theme '{name}' (available: {})", names.join(", "))
        };
        let Some(spec) = user.get(name) else {
            return Theme::built_in(name).ok_or_else(unknown);
        };
        let base = match spec.base.as_deref() {
            None => Theme::terminal(),
            Some(b) if b == name => return Err(format!("theme '{name}' can't be its own base")),
            Some(b) if user.contains_key(b) => {
                return Err(format!(
                    "theme '{name}': base '{b}' must be a built-in theme ({})",
                    BUILT_IN.join(", ")
                ));
            }
            Some(b) => Theme::built_in(b)
                .ok_or_else(|| format!("theme '{name}': unknown base '{b}' ({})", BUILT_IN.join(", ")))?,
        };
        spec.apply(base).map_err(|e| format!("theme '{name}': {e}"))
    }

    /// Adapts the theme to what the terminal can show.
    pub fn for_colors(self, colors: Colors) -> Theme {
        match colors {
            Colors::Auto | Colors::Truecolor => self,
            Colors::Indexed => self.map(to_256),
            Colors::None => self.map(|_| Color::Reset),
        }
    }

    fn map(self, f: impl Fn(Color) -> Color) -> Theme {
        Theme {
            background: f(self.background),
            text: f(self.text),
            accent: f(self.accent),
            dim: f(self.dim),
            error: f(self.error),
            normal: f(self.normal),
            on_color: f(self.on_color),
            key: f(self.key),
            target: f(self.target),
            fingers: self.fingers.map(|(v, d)| (f(v), f(d))),
        }
    }

    /// Base style for the whole screen.
    pub fn base(&self) -> Style {
        Style::new().fg(self.text).bg(self.background)
    }

    /// Text on a colored background (badges, cursor in the option bar, next key).
    /// Without colors, reversed video keeps it visible.
    pub fn on(&self, background: Color) -> Style {
        match background {
            Color::Reset => Style::new().reversed(),
            bg => Style::new().bg(bg).fg(self.on_color),
        }
    }
}

impl ThemeSpec {
    fn apply(&self, mut t: Theme) -> Result<Theme, String> {
        let set = |slot: &mut Color, value: &Option<String>, field: &str| -> Result<(), String> {
            if let Some(v) = value {
                *slot = parse_color(v).map_err(|e| format!("{field}: {e}"))?;
            }
            Ok(())
        };
        set(&mut t.background, &self.background, "background")?;
        set(&mut t.text, &self.text, "text")?;
        set(&mut t.accent, &self.accent, "accent")?;
        set(&mut t.dim, &self.dim, "dim")?;
        set(&mut t.error, &self.error, "error")?;
        set(&mut t.normal, &self.normal, "normal")?;
        set(&mut t.on_color, &self.on_color, "on_color")?;
        set(&mut t.key, &self.key, "key")?;
        set(&mut t.target, &self.target, "target")?;
        if let Some(list) = &self.fingers {
            let vivid: Vec<Color> = list
                .iter()
                .map(|c| parse_color(c))
                .collect::<Result<_, _>>()
                .map_err(|e| format!("fingers: {e}"))?;
            let vivid: [Color; 5] = vivid
                .try_into()
                .map_err(|_| "fingers: needs 5 colors (pinky, ring, middle, index, thumb)")?;
            t.fingers = fingers(vivid, t.background);
        }
        Ok(t)
    }
}

/// `#rrggbb`, a 0–255 palette index, or an ANSI name (`red`, `light-blue`, `dark-gray`, `reset`).
pub fn parse_color(s: &str) -> Result<Color, String> {
    Color::from_str(s).map_err(|_| {
        format!("'{s}' is not a color (use #rrggbb, a number from 0 to 255, or a name like red)")
    })
}

/// Nearest color of the 256-color palette (6×6×6 cube or gray ramp) for an RGB color.
pub fn to_256(c: Color) -> Color {
    let Color::Rgb(r, g, b) = c else { return c };
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let dist = |(r2, g2, b2): (u8, u8, u8)| {
        let d = |x: u8, y: u8| (x as i32 - y as i32).pow(2);
        d(r, r2) + d(g, g2) + d(b, b2)
    };
    let nearest = |v: u8| {
        (0..6)
            .min_by_key(|&i| (LEVELS[i] as i32 - v as i32).abs())
            .unwrap()
    };
    let (ri, gi, bi) = (nearest(r), nearest(g), nearest(b));
    let cube = (16 + 36 * ri + 6 * gi + bi) as u8;
    let cube_dist = dist((LEVELS[ri], LEVELS[gi], LEVELS[bi]));
    let avg = (r as u32 + g as u32 + b as u32) / 3;
    let gray_i = ((avg.saturating_sub(8) + 5) / 10).min(23) as u8;
    let gray = 8 + 10 * gray_i;
    if dist((gray, gray, gray)) < cube_dist {
        Color::Indexed(232 + gray_i)
    } else {
        Color::Indexed(cube)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_theme_resolves() {
        for name in BUILT_IN {
            let t = Theme::resolve(name, &BTreeMap::new()).unwrap();
            // The error color must differ from correct text, or mistakes only show by style.
            assert_ne!(t.error, t.text, "{name}");
            assert_ne!(t.accent, t.normal, "{name}");
        }
        assert!(
            Theme::resolve("solarized", &BTreeMap::new())
                .unwrap_err()
                .contains("nord")
        );
    }

    #[test]
    fn user_theme_overrides_its_base() {
        let spec = ThemeSpec {
            base: Some("nord".into()),
            accent: Some("#ff0000".into()),
            fingers: Some(vec![
                "#ffffff".into(),
                "1".into(),
                "2".into(),
                "3".into(),
                "red".into(),
            ]),
            ..ThemeSpec::default()
        };
        let user = BTreeMap::from([("mine".to_string(), spec)]);
        let t = Theme::resolve("mine", &user).unwrap();
        let nord = Theme::built_in("nord").unwrap();
        assert_eq!(t.accent, Color::Rgb(255, 0, 0));
        assert_eq!(t.background, nord.background);
        // RGB fingers fade into the background; others can't be mixed and stay as they are.
        assert_eq!(t.fingers[0].0, Color::Rgb(255, 255, 255));
        assert_eq!(
            t.fingers[0].1,
            mix(Color::Rgb(255, 255, 255), nord.background, 0.3)
        );
        assert_eq!(t.fingers[1], (Color::Indexed(1), Color::Indexed(1)));
        assert_eq!(t.fingers[4].0, Color::Red);
        // No base: the terminal theme.
        let user = BTreeMap::from([("plain".to_string(), ThemeSpec::default())]);
        assert_eq!(Theme::resolve("plain", &user).unwrap(), Theme::terminal());
    }

    #[test]
    fn bad_user_themes_are_errors() {
        let one = |spec: ThemeSpec| {
            let user = BTreeMap::from([("mine".to_string(), spec)]);
            Theme::resolve("mine", &user).unwrap_err()
        };
        let bad_color = one(ThemeSpec {
            accent: Some("#12345".into()),
            ..Default::default()
        });
        assert!(
            bad_color.contains("accent") && bad_color.contains("#12345"),
            "{bad_color}"
        );
        let few = one(ThemeSpec {
            fingers: Some(vec!["red".into()]),
            ..Default::default()
        });
        assert!(few.contains("5 colors"), "{few}");
        assert!(
            one(ThemeSpec {
                base: Some("mine".into()),
                ..Default::default()
            })
            .contains("own base")
        );
        assert!(
            one(ThemeSpec {
                base: Some("nope".into()),
                ..Default::default()
            })
            .contains("unknown base")
        );
    }

    #[test]
    fn color_names_and_numbers() {
        assert_eq!(parse_color("#00ff80"), Ok(Color::Rgb(0, 255, 128)));
        assert_eq!(parse_color("208"), Ok(Color::Indexed(208)));
        assert_eq!(parse_color("light-blue"), Ok(Color::LightBlue));
        assert_eq!(parse_color("reset"), Ok(Color::Reset));
        assert!(parse_color("256").is_err());
        assert!(parse_color("blurple").is_err());
    }

    #[test]
    fn rgb_to_256() {
        assert_eq!(to_256(Color::Rgb(0, 0, 0)), Color::Indexed(16));
        assert_eq!(to_256(Color::Rgb(255, 255, 255)), Color::Indexed(231));
        assert_eq!(to_256(Color::Rgb(255, 135, 0)), Color::Indexed(208));
        assert_eq!(to_256(Color::Rgb(128, 128, 128)), Color::Indexed(244));
        assert_eq!(to_256(Color::Rgb(0x28, 0x28, 0x28)), Color::Indexed(235));
        assert_eq!(to_256(Color::Cyan), Color::Cyan);
    }

    #[test]
    fn colors_detection_and_no_color() {
        assert_eq!(Colors::Auto.detect(Some("1"), Some("truecolor")), Colors::None);
        assert_eq!(
            Colors::Auto.detect(Some(""), Some("truecolor")),
            Colors::Truecolor
        );
        assert_eq!(Colors::Auto.detect(None, Some("24bit")), Colors::Truecolor);
        assert_eq!(Colors::Auto.detect(None, None), Colors::Indexed);
        assert_eq!(Colors::Truecolor.detect(Some("1"), None), Colors::Truecolor);
        let t = Theme::built_in("dracula").unwrap().for_colors(Colors::None);
        assert_eq!(t.accent, Color::Reset);
        assert_eq!(t.on(t.target), Style::new().reversed());
        let t = Theme::built_in("dracula").unwrap().for_colors(Colors::Indexed);
        assert!(matches!(t.background, Color::Indexed(_)));
    }
}
