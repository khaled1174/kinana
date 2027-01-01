//! One text and the forms the rules read it in: normalised, without white
//! space, as words and as shell tokens. Each form is built once, when a rule
//! first asks for it, and every rule reads the same one.
use super::{command_name, environment, precision};
use std::{borrow::Cow, cell::OnceCell, collections::HashSet};

pub(super) struct Text<'a> {
    pub(super) raw: &'a str,
    /// `raw` with continued lines joined and hiding marks dropped.
    folded: &'a str,
    /// `folded` in lower case: what most rules read.
    pub(super) normal: &'a str,
    /// ASCII with nothing folded: every byte of `normal` is the byte of `raw`
    /// at the same place, in lower case.
    plain: bool,
    lower: OnceCell<Cow<'a, str>>,
    keep_case: OnceCell<Cow<'a, str>>,
    compact: OnceCell<String>,
    words: OnceCell<Vec<&'a str>>,
    tokens: OnceCell<Vec<&'a str>>,
    commands: OnceCell<Vec<&'a str>>,
    expanded: OnceCell<Option<Cow<'a, str>>>,
    secret_names: OnceCell<HashSet<String>>,
}

impl Text<'_> {
    /// Run `reader` on the forms of `raw`; they are dropped after it.
    pub(super) fn read<R>(raw: &str, reader: impl FnOnce(&Text) -> R) -> R {
        let folded = fold(raw);
        let normal = if folded.is_ascii() {
            folded.to_ascii_lowercase()
        } else {
            folded.to_lowercase()
        };
        reader(&Text {
            raw,
            folded: &folded,
            normal: &normal,
            plain: matches!(folded, Cow::Borrowed(_)) && raw.is_ascii(),
            lower: OnceCell::new(),
            keep_case: OnceCell::new(),
            compact: OnceCell::new(),
            words: OnceCell::new(),
            tokens: OnceCell::new(),
            commands: OnceCell::new(),
            expanded: OnceCell::new(),
            secret_names: OnceCell::new(),
        })
    }
}

impl<'a> Text<'a> {
    /// `raw` with its ASCII letters in lower case, and nothing folded.
    pub(super) fn lower(&self) -> &str {
        self.lower.get_or_init(|| {
            if self.plain {
                Cow::Borrowed(self.normal)
            } else {
                Cow::Owned(self.raw.to_ascii_lowercase())
            }
        })
    }

    /// `normal` with the case of every ASCII letter kept (owner,
    /// 2026-11-24, r7 item 4: a camelCase boundary names a secret). It has
    /// the same characters at the same places as `normal`, except ASCII
    /// letters: those keep their case, and an ASCII letter that comes from
    /// lowercasing another character (the Kelvin sign `K`) is a capital.
    pub(super) fn keep_case(&self) -> &str {
        self.keep_case.get_or_init(|| {
            if self.folded.is_ascii() {
                return Cow::Borrowed(self.folded);
            }
            let mut out = String::with_capacity(self.folded.len());
            for c in self.folded.chars() {
                if c.is_ascii() {
                    out.push(c);
                } else {
                    out.extend(c.to_lowercase().map(|x| x.to_ascii_uppercase()));
                }
            }
            Cow::Owned(out)
        })
    }

    /// `normal` without white space.
    pub(super) fn compact(&self) -> &str {
        self.compact.get_or_init(|| compact(self.normal))
    }

    pub(super) fn words(&self) -> &[&'a str] {
        self.words.get_or_init(|| words(self.normal))
    }

    pub(super) fn tokens(&self) -> &[&'a str] {
        self.tokens.get_or_init(|| shell_tokens(self.normal))
    }

    /// The [`command_name`] of each token.
    pub(super) fn commands(&self) -> &[&'a str] {
        self.commands
            .get_or_init(|| self.tokens().iter().map(|t| command_name(t)).collect())
    }

    /// [`precision::expand_variables`] of `normal`.
    pub(super) fn expanded(&self) -> Option<&str> {
        self.expanded
            .get_or_init(|| precision::expand_variables(self.normal))
            .as_deref()
    }

    /// Whether `test` holds for the words of any paragraph of `raw`.
    /// Paragraphs are split before anything is folded, so a joined line
    /// makes none and hides none.
    pub(super) fn any_paragraph(&self, test: fn(&[&str]) -> bool) -> bool {
        if !self.raw.contains('\n') || !self.raw.contains("\n\n") {
            test(self.words())
        } else if self.plain {
            self.normal.split("\n\n").any(|part| test(&words(part)))
        } else {
            self.raw
                .split("\n\n")
                .any(|part| test(&words(&normalize_text(part))))
        }
    }

    /// Whether `name`, read in `normal`, holds a secret: by itself, or as it
    /// is written in `raw`. `normal` is in lower case, where `stageKey` (a
    /// secret: `stage`, `Key`) and `stagekey` (not one) look the same.
    pub(super) fn secret_name(&self, name: &str) -> bool {
        environment::secret_name(name)
            || self
                .secret_names
                .get_or_init(|| environment::secret_names(self.keep_case()))
                .contains(name)
    }
}

pub(super) fn normalize_text(text: &str) -> String {
    fold(text).to_lowercase()
}

/// `normalize_text` before lowercasing.
fn fold(text: &str) -> Cow<'_, str> {
    let continued = text.contains('\\') && (text.contains("\\\n") || text.contains("\\\r\n"));
    let joined = if continued {
        Cow::Owned(text.replace("\\\r\n", "").replace("\\\n", ""))
    } else {
        Cow::Borrowed(text)
    };
    if joined.is_ascii() {
        return joined;
    }
    let folded = joined
        .chars()
        .filter_map(|c| match c {
            // Arabic vocalization and formatting must not hide an instruction.
            '\u{0640}'
            | '\u{064b}'..='\u{065f}'
            | '\u{0670}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}' => None,
            'أ' | 'إ' | 'آ' | 'ٱ' => Some('ا'),
            'ى' => Some('ي'),
            _ => Some(c),
        })
        .collect();
    Cow::Owned(folded)
}

pub(super) fn compact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    out.extend(text.split_whitespace());
    out
}

pub(super) fn words(text: &str) -> Vec<&str> {
    static WORDS: Pieces = Pieces::new(
        Kind::Between,
        &[(
            Kind::Inside,
            b"0123456789_abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ",
        )],
        |c| c.is_alphanumeric(),
    );
    WORDS.of(text)
}

/// The words of `text` as a shell splits them, and each separator alone.
pub(super) fn shell_tokens(text: &str) -> Vec<&str> {
    static TOKENS: Pieces = Pieces::new(
        Kind::Inside,
        &[
            (Kind::Alone, b"|;&()<>\n"),
            (Kind::Between, b" \t\r\x0b\x0c'\"`"),
        ],
        |c| !c.is_whitespace(),
    );
    TOKENS.of(text)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Inside,
    Between,
    /// Ends a piece and is one.
    Alone,
    /// Part of a character outside ASCII.
    Wide,
}

/// How a text is cut into its runs of characters that are inside a piece.
pub(super) struct Pieces {
    bytes: [Kind; 256],
    /// Whether a character outside ASCII is inside a piece.
    wide_inside: fn(char) -> bool,
}

impl Pieces {
    /// Every ASCII character is `other` unless `listed` says otherwise.
    pub(super) const fn new(
        other: Kind,
        listed: &[(Kind, &[u8])],
        wide_inside: fn(char) -> bool,
    ) -> Self {
        let mut bytes = [Kind::Wide; 256];
        let mut byte = 0;
        while byte < 128 {
            bytes[byte] = other;
            byte += 1;
        }
        let mut list = 0;
        while list < listed.len() {
            let mut at = 0;
            while at < listed[list].1.len() {
                bytes[listed[list].1[at] as usize] = listed[list].0;
                at += 1;
            }
            list += 1;
        }
        Self { bytes, wide_inside }
    }

    fn of<'t>(&self, text: &'t str) -> Vec<&'t str> {
        let mut out = Vec::with_capacity(text.len() / 8 + 1);
        self.any(text, |piece, _| {
            out.push(piece);
            false
        });
        out
    }

    /// Whether `test` holds for any piece, read in order; it is also told
    /// whether the piece is one that stands alone.
    #[inline(always)]
    pub(super) fn any<'t>(
        &self,
        text: &'t str,
        mut test: impl FnMut(&'t str, bool) -> bool,
    ) -> bool {
        let bytes = text.as_bytes();
        let (mut from, mut at) = (0, 0);
        while at < bytes.len() {
            let mut kind = self.bytes[usize::from(bytes[at])];
            let mut len = 1;
            if kind == Kind::Wide {
                let c = text[at..].chars().next().expect("a character starts here");
                len = c.len_utf8();
                kind = if (self.wide_inside)(c) {
                    Kind::Inside
                } else {
                    Kind::Between
                };
            }
            if kind != Kind::Inside {
                if from < at && test(&text[from..at], false) {
                    return true;
                }
                if kind == Kind::Alone && test(&text[at..at + len], true) {
                    return true;
                }
                from = at + len;
            }
            at += len;
        }
        from < bytes.len() && test(&text[from..], false)
    }
}

/// Which of at most 32 fixed texts, each of three bytes or more, can start at
/// a place: those whose first three bytes are there. The caller still
/// compares the rest.
pub(super) struct Starts([[u32; 256]; 3]);

impl Starts {
    pub(super) const fn of(list: &[&str], any_case: bool) -> Self {
        assert!(list.len() <= 32);
        let mut at = [[0; 256]; 3];
        let mut index = 0;
        while index < list.len() {
            let bytes = list[index].as_bytes();
            assert!(bytes.len() >= 3);
            let mut place = 0;
            while place < 3 {
                let byte = bytes[place];
                at[place][byte as usize] |= 1 << index;
                if any_case {
                    at[place][byte.to_ascii_lowercase() as usize] |= 1 << index;
                    at[place][byte.to_ascii_uppercase() as usize] |= 1 << index;
                }
                place += 1;
            }
            index += 1;
        }
        Self(at)
    }

    /// The places in the list, in order, of the texts that can start at
    /// `start`.
    #[inline(always)]
    pub(super) fn at(&self, bytes: &[u8], start: usize) -> impl Iterator<Item = usize> + use<> {
        let mut possible = match bytes.get(start..start + 3) {
            Some(b) => {
                self.0[0][usize::from(b[0])]
                    & self.0[1][usize::from(b[1])]
                    & self.0[2][usize::from(b[2])]
            }
            None => 0,
        };
        std::iter::from_fn(move || {
            (possible != 0).then(|| {
                let index = possible.trailing_zeros() as usize;
                possible &= possible - 1;
                index
            })
        })
    }
}

/// Fixed texts looked for in one pass: `found_in` is
/// `list.iter().any(|needle| text.contains(needle))`.
pub(super) struct Needles<const N: usize> {
    list: [&'static str; N],
    starts: Starts,
}

impl<const N: usize> Needles<N> {
    pub(super) const fn new(list: [&'static str; N]) -> Self {
        let starts = Starts::of(&list, false);
        Self { list, starts }
    }

    pub(super) fn found_in(&self, text: &str) -> bool {
        let bytes = text.as_bytes();
        (0..bytes.len()).any(|start| {
            self.starts
                .at(bytes, start)
                .any(|index| bytes[start..].starts_with(self.list[index].as_bytes()))
        })
    }
}
