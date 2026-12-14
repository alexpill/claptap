use serde::Deserialize;

use crate::typing::Next;

/// What the on-screen guide under the words shows.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Guide {
    #[default]
    Off,
    Keyboard,
    Hands,
    Both,
}

impl Guide {
    pub const ALL: [Guide; 4] = [Guide::Off, Guide::Keyboard, Guide::Hands, Guide::Both];

    /// The config file spelling.
    pub fn name(self) -> &'static str {
        match self {
            Guide::Off => "off",
            Guide::Keyboard => "keyboard",
            Guide::Hands => "hands",
            Guide::Both => "both",
        }
    }

    /// `H` in normal mode: off → both → keyboard → hands → off.
    pub fn next(self) -> Guide {
        match self {
            Guide::Off => Guide::Both,
            Guide::Both => Guide::Keyboard,
            Guide::Keyboard => Guide::Hands,
            Guide::Hands => Guide::Off,
        }
    }

    /// Which parts to draw, `(board, hands)`, in `width` columns: `both` drops the hands when
    /// the board and the hands (`gap` columns apart, plus borders) don't fit side by side.
    pub fn parts(self, width: u16, board: u16, hands: u16, gap: u16) -> (bool, bool) {
        match self {
            Guide::Off => (false, false),
            Guide::Keyboard => (true, false),
            Guide::Hands => (false, true),
            Guide::Both => (true, width >= board + gap + hands + 4),
        }
    }
}

/// A keyboard layout: the unshifted character of each key, row by row (number row, top, home,
/// bottom). Fingers depend on the physical position only, so they are shared per board.
pub struct Layout {
    pub name: &'static str,
    /// ISO boards have an extra key left of Z and one left of Enter; ANSI has `\` above Enter.
    pub iso: bool,
    pub rows: [&'static str; 4],
}

pub const LAYOUTS: &[Layout] = &[
    Layout {
        name: "qwerty",
        iso: false,
        rows: ["`1234567890-=", "qwertyuiop[]\\", "asdfghjkl;'", "zxcvbnm,./"],
    },
    Layout {
        name: "azerty",
        iso: true,
        rows: ["²&é\"'(-è_çà)=", "azertyuiop^$", "qsdfghjklmù*", "<wxcvbn,;:!"],
    },
    Layout {
        name: "qwertz",
        iso: true,
        rows: ["^1234567890ß´", "qwertzuiopü+", "asdfghjklöä#", "<yxcvbnm,.-"],
    },
    Layout {
        name: "colemak",
        iso: false,
        rows: ["`1234567890-=", "qwfpgjluy;[]\\", "arstdhneio'", "zxcvbkm,./"],
    },
    Layout {
        name: "dvorak",
        iso: false,
        rows: ["`1234567890[]", "',.pyfgcrl/=\\", "aoeuidhtns-", ";qjkxbmwvz"],
    },
    Layout {
        name: "qwerty-uk",
        iso: true,
        rows: ["`1234567890-=", "qwertyuiop[]", "asdfghjkl;'#", "\\zxcvbnm,./"],
    },
];

/// Finger per key, same shape as `Layout::rows`. 0-3 left pinky..index, 4-7 right index..pinky.
const FINGERS_ISO: [&[u8]; 4] = [
    &[0, 0, 1, 2, 3, 3, 4, 4, 5, 6, 7, 7, 7],
    &[0, 1, 2, 3, 3, 4, 4, 5, 6, 7, 7, 7],
    &[0, 1, 2, 3, 3, 4, 4, 5, 6, 7, 7, 7],
    &[0, 0, 1, 2, 3, 3, 4, 4, 5, 6, 7],
];
const FINGERS_ANSI: [&[u8]; 4] = [
    &[0, 0, 1, 2, 3, 3, 4, 4, 5, 6, 7, 7, 7],
    &[0, 1, 2, 3, 3, 4, 4, 5, 6, 7, 7, 7, 7],
    &[0, 1, 2, 3, 3, 4, 4, 5, 6, 7, 7],
    &[0, 1, 2, 3, 3, 4, 4, 5, 6, 7],
];
pub const THUMB: u8 = 8;
const LEFT_PINKY: u8 = 0;
const RIGHT_PINKY: u8 = 7;

pub const FINGER_NAMES: [&str; 9] = [
    "left pinky",
    "left ring",
    "left middle",
    "left index",
    "right index",
    "right middle",
    "right ring",
    "right pinky",
    "thumb",
];

#[derive(Debug, PartialEq)]
pub struct Key {
    pub row: usize,
    pub col: usize,
    pub finger: u8,
    pub shift: bool,
}

impl Layout {
    pub fn by_name(name: &str) -> Option<usize> {
        LAYOUTS.iter().position(|l| l.name == name)
    }

    fn fingers(&self) -> &[&'static [u8]; 4] {
        if self.iso { &FINGERS_ISO } else { &FINGERS_ANSI }
    }

    pub fn finger(&self, row: usize, col: usize) -> u8 {
        self.fingers()[row][col]
    }

    /// Where `c` is typed. Uppercase letters are their lowercase key plus shift.
    // shortcut: only unshifted keys and shifted letters; add shifted symbols (and AZERTY digits,
    // dead keys for ê/ü...) when punctuation and numbers modes land.
    pub fn find(&self, c: char) -> Option<Key> {
        let lower = c.to_lowercase().next()?;
        self.rows.iter().enumerate().find_map(|(row, keys)| {
            let col = keys.chars().position(|k| k == lower)?;
            Some(Key {
                row,
                col,
                finger: self.finger(row, col),
                shift: lower != c,
            })
        })
    }
}

/// What to press next and with which fingers.
#[derive(Debug, PartialEq)]
pub struct Hint {
    /// The key on the board, None for space, backspace or a character missing from the layout.
    pub key: Option<Key>,
    /// The finger for the key, then the shift pinky if needed.
    pub fingers: Vec<u8>,
}

impl Layout {
    pub fn hint(&self, next: Next) -> Hint {
        match next {
            Next::Backspace => Hint {
                key: None,
                fingers: vec![RIGHT_PINKY],
            },
            Next::Char(' ') => Hint {
                key: None,
                fingers: vec![THUMB],
            },
            Next::Char(c) => match self.find(c) {
                Some(k) => {
                    let mut fingers = vec![k.finger];
                    if k.shift {
                        // Shift with the other hand's pinky.
                        fingers.push(if k.finger < 4 { RIGHT_PINKY } else { LEFT_PINKY });
                    }
                    Hint {
                        key: Some(k),
                        fingers,
                    }
                }
                None => Hint {
                    key: None,
                    fingers: vec![],
                },
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guide_cycles_and_fits() {
        let mut g = Guide::Off;
        let mut seen = vec![];
        for _ in 0..4 {
            g = g.next();
            seen.push(g);
        }
        assert_eq!(seen, [Guide::Both, Guide::Keyboard, Guide::Hands, Guide::Off]);
        // Board 60 + gap 4 + hands 24 + borders 4 = 92 columns.
        assert_eq!(Guide::Both.parts(92, 60, 24, 4), (true, true));
        assert_eq!(Guide::Both.parts(91, 60, 24, 4), (true, false));
        assert_eq!(Guide::Keyboard.parts(200, 60, 24, 4), (true, false));
        assert_eq!(Guide::Hands.parts(40, 60, 24, 4), (false, true));
        assert_eq!(Guide::Off.parts(200, 60, 24, 4), (false, false));
    }

    #[test]
    fn hints() {
        let q = &LAYOUTS[0];
        assert_eq!(q.hint(Next::Char('f')).fingers, vec![3]);
        assert_eq!(q.hint(Next::Char('F')).fingers, vec![3, RIGHT_PINKY]);
        assert_eq!(q.hint(Next::Char('P')).fingers, vec![7, LEFT_PINKY]);
        assert_eq!(
            q.hint(Next::Char(' ')),
            Hint {
                key: None,
                fingers: vec![THUMB]
            }
        );
        assert_eq!(q.hint(Next::Backspace).fingers, vec![RIGHT_PINKY]);
        assert!(q.hint(Next::Char('ê')).fingers.is_empty());
    }

    #[test]
    fn rows_match_finger_map() {
        for l in LAYOUTS {
            for (row, keys) in l.rows.iter().enumerate() {
                assert_eq!(
                    keys.chars().count(),
                    l.fingers()[row].len(),
                    "{} row {row}",
                    l.name
                );
            }
        }
    }

    #[test]
    fn home_row_fingers() {
        let qwerty = &LAYOUTS[0];
        assert_eq!(
            FINGER_NAMES[qwerty.find('f').unwrap().finger as usize],
            "left index"
        );
        assert_eq!(
            FINGER_NAMES[qwerty.find('j').unwrap().finger as usize],
            "right index"
        );
        assert_eq!(qwerty.find('a').unwrap().finger, 0);
        // Same key position, different letter on AZERTY.
        let azerty = &LAYOUTS[Layout::by_name("azerty").unwrap()];
        assert_eq!(
            azerty.find('q').unwrap(),
            Key {
                row: 2,
                col: 0,
                finger: 0,
                shift: false
            }
        );
        assert_eq!(azerty.find('é').unwrap().finger, 1);
    }

    #[test]
    fn ansi_and_iso_agree_on_letters() {
        let (ansi, iso) = (&LAYOUTS[0], &LAYOUTS[Layout::by_name("qwerty-uk").unwrap()]);
        // `\` differs on purpose: right pinky above Enter on ANSI, left of Z on ISO.
        for c in ('a'..='z').chain(";',./".chars()) {
            assert_eq!(ansi.find(c).unwrap().finger, iso.find(c).unwrap().finger, "{c}");
        }
        assert_eq!(ansi.find('z').unwrap().col, 0);
        assert_eq!(iso.find('z').unwrap().col, 1);
    }

    #[test]
    fn uppercase_needs_shift() {
        let k = LAYOUTS[0].find('T').unwrap();
        assert!(k.shift);
        assert_eq!((k.row, k.col), (1, 4));
        assert_eq!(LAYOUTS[0].find('ê'), None);
    }
}
