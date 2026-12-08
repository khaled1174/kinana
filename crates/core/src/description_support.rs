//! KIN-27 (owner, 2026-12-04; rule of 2026-12-05): a proposed description
//! is tied to the skill's own text. Every sentence of it that is not, word
//! for word, one of the sentences of the original description needs a
//! quote, given by the agent, from the skill's `SKILL.md` (its body) or a
//! file under its `references/`.
//!
//! Owner's decision of 2026-12-05 (R9-1 and R9-2): a new sentence is
//! supported only when it is copied word for word as a whole sentence of
//! that file: the agent's quote is the sentence itself, and the sentence is
//! one of the file's [`whole_sentences`]. Both sides are compared after
//! whitespace normalization only: every run of whitespace is one space and
//! the ends are trimmed; letter case and punctuation count. Anything else
//! goes to a person. Automatic approval of descriptions is off unless the
//! user turns it on (`auto_approve_descriptions`). The negation,
//! restriction and condition word lists no longer decide anything: they
//! only give [`hints`] shown in «إظهار الفروق».
//!
//! The quote, the file name and the sentence are agent output: data, never
//! instructions. Only a file inside the skill's own directory is read, never
//! through a symbolic link, never above [`QUOTE_FILE_LIMIT`] bytes; nothing
//! read is returned except the agent's own quote when it was found.
use crate::pinned::{Dir, Opened};
use crate::{ClassificationProposal, SupportClaim};
use serde::Serialize;
use std::collections::HashSet;
use std::ffi::OsStr;
use std::io::Read;
use std::path::{Component, Path};

/// The fewest words a quote must hold (recommendation of the implementer,
/// waiting for the owner): a quote of one or two words supports almost any
/// sentence.
pub const QUOTE_MIN_WORDS: usize = 3;
/// The fewest characters a quote must hold after whitespace normalization
/// (recommendation of the implementer, waiting for the owner).
pub const QUOTE_MIN_CHARACTERS: usize = 15;
/// The largest file a quote is looked for in, in bytes. A larger file is not
/// read, and the sentence counts as unsupported.
pub const QUOTE_FILE_LIMIT: u64 = 1024 * 1024;

/// No item in `description_support` names this sentence.
pub const QUOTE_MISSING: &str = "QUOTE_MISSING";
/// The named file is not `SKILL.md` or a file under `references/` of this
/// skill: another path, `..`, an absolute path, a symbolic link on the way,
/// not a regular file, a file with more than one hard link, missing, larger
/// than [`QUOTE_FILE_LIMIT`] or not UTF-8 text.
pub const QUOTE_FILE_NOT_ALLOWED: &str = "QUOTE_FILE_NOT_ALLOWED";
/// The quote is empty or shorter than [`QUOTE_MIN_WORDS`] words or
/// [`QUOTE_MIN_CHARACTERS`] characters.
pub const QUOTE_TOO_SHORT: &str = "QUOTE_TOO_SHORT";
/// The quote is not word for word in the named file.
pub const QUOTE_NOT_FOUND: &str = "QUOTE_NOT_FOUND";
/// The quote is word for word in the named file, but it is not the
/// sentence itself, word for word (owner, 2026-12-05). Before that rule it
/// meant that a word of the sentence was missing from the quote; records
/// made then keep the code.
pub const QUOTE_UNRELATED: &str = "QUOTE_UNRELATED";
/// The quote is the sentence and is word for word in the named file, but
/// only as part of a longer sentence there, not as one of its
/// [`whole_sentences`] (owner, 2026-12-05): "Delete the build cache." in
/// "Delete the build cache, as long as the user agrees." or after "- ".
pub const QUOTE_NOT_WHOLE_SENTENCE: &str = "QUOTE_NOT_WHOLE_SENTENCE";
/// Not given since the owner's decision of 2026-12-05: a negation,
/// restriction or condition word (in the sentence, the quote or the text
/// around it) sent the sentence to a person. Records made before keep the
/// code, and the review screen still reads it.
pub const NEGATION_NEEDS_REVIEW: &str = "NEGATION_NEEDS_REVIEW";

/// A [`hints`] entry: the sentence holds one of [`NEGATION_WORDS`] (as
/// [`words`] reads them) or [`NEGATION_MARKS`].
pub const HINT_NEGATION: &str = "NEGATION";
/// A [`hints`] entry: the sentence holds one of [`PROHIBITION_WORDS`].
pub const HINT_RESTRICTION: &str = "RESTRICTION";
/// A [`hints`] entry: the sentence holds one of [`CONDITION_WORDS`].
pub const HINT_CONDITION: &str = "CONDITION";
/// A [`hints`] entry: the sentence holds a character Kinana does not read
/// plainly, or marks inside a word ([`marked`]), that could hide one of the
/// words above.
pub const HINT_UNUSUAL_CHARACTERS: &str = "UNUSUAL_CHARACTERS";

/// A sentence of the active description that the proposed description
/// leaves out (security review of 0.8, I2; every sentence since the
/// re-review, round 2, N1 and N3; recommendation of the coordinator,
/// waiting for the owner).
pub const ORIGINAL_SENTENCE_DROPPED: &str = "ORIGINAL_SENTENCE_DROPPED";

/// The sentences of `original` (the active description) that are not,
/// word for word, sentences of `proposed` (both split by [`sentences`],
/// after whitespace normalization), in order, each once, as unsupported
/// results with [`ORIGINAL_SENTENCE_DROPPED`] and no file or quote. Since
/// the security re-review of 0.8 (round 2, N1 and N3) every sentence counts,
/// not only one with a word of negation or restriction: a restriction can
/// be written with any words (recommendation of the implementer, waiting
/// for the owner).
pub fn dropped(original: &str, proposed: &str) -> Vec<SentenceSupport> {
    let kept = sentences(proposed);
    let mut result: Vec<SentenceSupport> = Vec::new();
    for sentence in sentences(original) {
        if kept.contains(&sentence) || result.iter().any(|item| item.sentence == sentence) {
            continue;
        }
        result.push(SentenceSupport {
            supported: false,
            reason_code: Some(ORIGINAL_SENTENCE_DROPPED.into()),
            file: None,
            quote: None,
            hints: hints(&sentence),
            sentence,
        });
    }
    result
}

/// Whether `text` holds a hidden or reordering character, by the rule names
/// use ([`crate::names::hidden_or_reordering`]): a direction control
/// (U+202A to U+202E, U+2066 to U+2069, U+200E, U+200F), a zero-width or
/// other default-ignorable or format character (U+200B, U+2060, U+FEFF,
/// ...), or whitespace other than a space. A line break, a tab or a carriage
/// return, which whitespace normalization turns into a space, is not one.
/// Rust does not count most of them as control characters, and they hide
/// or reorder what the review screen shows (security review of 0.8, widened
/// by the automated review of its fixes).
pub fn has_direction_control(text: &str) -> bool {
    text.chars().any(|character| {
        !matches!(character, '\n' | '\t' | '\r') && crate::names::hidden_or_reordering(character)
    })
}

/// One new sentence of a proposed description and what was found for it,
/// or (with [`ORIGINAL_SENTENCE_DROPPED`]) a sentence of the original it
/// leaves out.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SentenceSupport {
    /// The sentence, whitespace-normalized.
    pub sentence: String,
    pub supported: bool,
    /// Why the sentence is not supported; absent when it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
    /// The file the agent named, when it is `SKILL.md` or a path under
    /// `references/`; `null` otherwise.
    pub file: Option<String>,
    /// The agent's quote (whitespace-normalized), when it gave one.
    pub quote: Option<String>,
    /// [`hints`] of the sentence, for «إظهار الفروق» only (owner,
    /// 2026-12-05); absent when there is none. They never decide
    /// `supported`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hints: Vec<String>,
}

/// `text` with every run of whitespace made one space and the ends trimmed.
pub fn normalized(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The sentences of `text` after whitespace normalization. A sentence ends
/// at `.`, `!`, `?` or `؟` followed by a space or the end of the text, and
/// keeps that mark; text after the last mark is one more sentence.
pub fn sentences(text: &str) -> Vec<String> {
    let text = normalized(text);
    let mut result = Vec::new();
    let mut current = String::new();
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        current.push(character);
        if matches!(character, '.' | '!' | '?' | '؟')
            && characters.peek().is_none_or(|next| *next == ' ')
        {
            let sentence = current.trim();
            if !sentence.is_empty() {
                result.push(sentence.to_owned());
            }
            current.clear();
        }
    }
    let rest = current.trim();
    if !rest.is_empty() {
        result.push(rest.to_owned());
    }
    result
}

/// The sentences of `proposed` that are not one of the sentences of
/// `original`, word for word (both split by [`sentences`], so both
/// whitespace-normalized), in order, each once. A part of an original
/// sentence, or a passage across two, is new (security review of 0.8, C1):
/// cutting "Never" off a sentence reverses it.
pub fn new_sentences(original: &str, proposed: &str) -> Vec<String> {
    let original = sentences(original);
    let mut result: Vec<String> = Vec::new();
    for sentence in sentences(proposed) {
        if !original.contains(&sentence) && !result.contains(&sentence) {
            result.push(sentence);
        }
    }
    result
}

/// The negation words (security re-review of 0.8, round 3, R3-1;
/// recommendation of the coordinator, waiting for the owner). One of them in
/// a sentence gives it [`HINT_NEGATION`] (owner, 2026-12-05; from round 5
/// to then it sent the sentence to a person, [`NEGATION_NEEDS_REVIEW`]).
/// «ما» is left out: it is mostly a relative
/// pronoun. "n't" is read as "not" by [`words`]. "nots" and "donts" are
/// the plural of a list heading ("Don'ts" is read "do nots", and "Donts" or
/// "dos-and-donts" hold "donts"; round 5, R4-2). «مو», «مب», «مش» and
/// «موب» are the dialect negations (security re-review round 6, R6-1).
/// Cross-review R8: «لى» for «لا», «بلا» ("without") and "donot"; the
/// prohibitions are [`PROHIBITION_WORDS`].
pub const NEGATION_WORDS: &[&str] = &[
    "not", "no", "never", "none", "nor", "neither", "without", "cannot", "nothing", "nobody",
    "nowhere", "dont", "cant", "wont", "doesnt", "isnt", "arent", "shouldnt", "mustnt", "nots",
    "donts", "لا", "لن", "لم", "ليس", "ليست", "دون", "بدون", "غير", "عدم", "مو", "مب", "مش", "موب",
    "لى", "بلا", "donot",
];

/// The prohibition words (cross-review R8; the coordinator's decision,
/// waiting for the owner), as stems [`prohibitions`] reads: "avoid",
/// "forbid", "forbad", "prohibit", "ban", and the Arabic «منع», «ممنوع»,
/// «حظر», «محظور», «تجنب», «جتنب» («اجتنب») and «إياك» (read «اياك» by
/// [`folded`]), found anywhere in a word («يمنع», «يتجنب», «لتجنب»,
/// «الممنوعة»; security re-review round 7, R7-2); since round 8 (R8-1)
/// also "refrain", "beware", "disallow", «حذر» («احذر»), «حذار», «متنع»
/// («امتنع»), «حرم» («يحرم») and «بتعد» («ابتعد»); and since
/// cross-review round 9 "stop", "limit" ("off-limits"), "warn", "caution",
/// "pitfall", "antipattern", "anti" (a whole word only: "Anti-patterns",
/// not "anticipate") and «حرام». Unlike [`NEGATION_WORDS`], they do not
/// always send the sentence to a person: the sentence's ones must be the
/// quote's, in order, and the window must hold no other one (automated
/// review of the first version, which let any one in the sentence hide the
/// others). "Avoid collecting sensitive personal information." quoting
/// "avoid collecting sensitive personal information" keeps the restriction;
/// "Delete files outside the build folder." quoting a line under "Avoid:"
/// drops it.
pub const PROHIBITION_WORDS: &[&str] = &[
    "avoid",
    "forbid",
    "forbad",
    "prohibit",
    "ban",
    "refrain",
    "beware",
    "disallow",
    "stop",
    "limit",
    "warn",
    "caution",
    "pitfall",
    "antipattern",
    "anti",
    "منع",
    "ممنوع",
    "حظر",
    "محظور",
    "تجنب",
    "جتنب",
    "اياك",
    "حذر",
    "حذار",
    "متنع",
    "حرم",
    "حرام",
    "بتعد",
];

/// The cross marks read as a negation wherever they are in a line of the
/// window, the quote or the sentence (round 5, R4-3; the coordinator's
/// decision, waiting for the owner): ❌ U+274C, ✗ U+2717, ✘ U+2718, 🚫
/// U+1F6AB and ⛔ U+26D4. A mark followed by a variation selector is still
/// the mark. Other marks are not covered (docs/SPEC.md).
pub const NEGATION_MARKS: &[char] = &['\u{274C}', '\u{2717}', '\u{2718}', '\u{1F6AB}', '\u{26D4}'];

/// The characters read as an apostrophe before the "n't" rule of [`words`]
/// (round 4 follow-up, item 2): U+2019, U+2018, U+02BC, U+0060, U+00B4 and
/// U+FF07.
const APOSTROPHES: &[char] = &[
    '\u{2019}', '\u{2018}', '\u{02BC}', '\u{0060}', '\u{00B4}', '\u{FF07}',
];

/// The negation word `word` (one of [`words`]) stands for, if any: itself
/// when it is one of [`NEGATION_WORDS`], or an Arabic one of them after a
/// single one-letter proclitic و, ف or ا (أ is read ا by [`folded`]: «ولا»,
/// «فلم», «ألم»; round 4 follow-up, item 2), or the word with its digits
/// read as the letters they look like when it mixes digits and letters
/// ("n0t", "n3ver", "w1thout"; automated review of 1cfea67), also as a
/// "<stem>nt" contraction ("d1dnt"; automated review of 938689b). The proclitic
/// is stripped for this comparison only.
fn negation(word: &str) -> Option<&'static str> {
    let known = |word: &str| NEGATION_WORDS.iter().copied().find(|known| *known == word);
    if let Some(found) = known(word) {
        return Some(found);
    }
    // Cross-review R8: «لىس» is «ليس» with a dotless yeh; ى is not folded
    // by [`folded`], so «لى» (for «لا») and «على» stay themselves.
    if word.contains('\u{0649}')
        && let Some(found) = negation(&word.replace('\u{0649}', "\u{064A}"))
    {
        return Some(found);
    }
    // Cross-review R8: a negation joined to the next word, «لا» before a
    // present-tense verb («لاتحذف», «لايجوز»; «لازم» and «لاعب» are not)
    // and "never" ("Neverdelete").
    let joined = |word: &str| {
        let mut rest = word.chars();
        word.starts_with("لا")
            && rest
                .nth(2)
                .is_some_and(|next| matches!(next, 'ت' | 'ي' | 'ن' | 'ا'))
            && rest.next().is_some()
    };
    if joined(word) || joined(word.strip_prefix(['و', 'ف']).unwrap_or(word)) {
        return Some("لا");
    }
    // Automated review of f62fcb8: "Dontdelete", "Donotdelete" and
    // "Cannotdelete" too ("not" is left out: note, notice, notify).
    for joined in ["never", "dont", "donot", "cannot"] {
        if word.len() > joined.len() && word.starts_with(joined) {
            return Some(joined);
        }
    }
    if word.chars().any(|c| c.is_ascii_digit()) && word.chars().any(|c| c.is_ascii_alphabetic()) {
        let letters = word
            .chars()
            .map(|character| match character {
                '0' => 'o',
                '1' => 'i',
                '3' => 'e',
                '4' => 'a',
                '5' => 's',
                '7' => 't',
                other => other,
            })
            .collect::<String>();
        if let Some(found) = known(&letters) {
            return Some(found);
        }
        // Automated review of 938689b: the "<stem>nt" rule of [`words`]
        // runs before this reading, so "d1dnt" ("didnt") is checked here.
        if letters
            .strip_suffix("nt")
            .is_some_and(|stem| CONTRACTION_STEMS.contains(&stem))
        {
            return Some("not");
        }
    }
    let rest = word.strip_prefix(['و', 'ف', 'ا'])?;
    // «لى» only stands alone: «إلى» (read «الى») is "to".
    known(rest).filter(|found| !found.is_ascii() && *found != "لى")
}

/// The words of `text`: its runs of letters and digits, lowercased, after
/// removing the Arabic diacritics (U+064B to U+065F, U+0670), the tatweel
/// (U+0640) and the [`invisible`] characters, with the Latin-1 letters read
/// without their accent and the Arabic look-alikes read as one letter
/// ([`folded`]: "nöt" is "not", «لىس» is «ليس»). A contraction "n't" (with ', one of [`APOSTROPHES`] or any one
/// mark that is not a letter, digit or whitespace) is read as the word
/// "not": "don't" is "do not", "doesn't" "does not", and "can't" and
/// "won't" are "can not" and "will not". Any other character splits words:
/// "rm -rf" is "rm" and "rf". A known stem plus "nt" is "<stem> not"
/// ([`CONTRACTION_STEMS`]).
fn words(text: &str) -> Vec<String> {
    let text = text
        .chars()
        .filter(|character| {
            !matches!(character, '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{0640}')
                && !invisible(*character)
        })
        .collect::<String>()
        .to_lowercase()
        .chars()
        .map(folded)
        // Security re-review round 6, R6-2, and the automated review of
        // its fix: Markdown emphasis and code marks are dropped first, so
        // the contraction rules read the text as it renders ("n**o**t" is
        // "not"; a mark inside a word is also [`marked`]). "_" is dropped
        // here too ("nev_er" is "never"); [`negated_text`] also reads it
        // as a space ("not_delete").
        .filter(|character| !matches!(character, '*' | '_' | '~' | '`'))
        .collect::<String>();
    // Round 4 follow-up 4, rule 1: any one character that is neither a
    // letter, a digit nor whitespace, between an "n" ending a letter run
    // and a "t" ending a word, is an apostrophe ("don˙t" is "don't").
    let mut characters = text.chars().collect::<Vec<_>>();
    for index in 1..characters.len().saturating_sub(1) {
        let mark = characters[index];
        if !mark.is_alphanumeric()
            && !mark.is_whitespace()
            && characters[index - 1] == 'n'
            && characters[index + 1] == 't'
            && characters
                .get(index + 2)
                .is_none_or(|next| !next.is_alphanumeric())
        {
            characters[index] = '\'';
        }
    }
    let text = characters
        .into_iter()
        .collect::<String>()
        .replace(APOSTROPHES, "'")
        .replace("can't", "can not")
        .replace("won't", "will not")
        .replace("n't", " not");
    // Round 4 follow-up 4, rule 2: a contraction written without an
    // apostrophe, a whole word made of a known stem and "nt", is
    // "<stem> not" ("didnt" is "did not"); "want", "event" or "parent" are
    // not touched.
    let mut result = Vec::new();
    for word in text
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
    {
        // Round 5 (fail closed): a contraction split by whitespace, a lone
        // "t" right after a word ending in "n" ("don t"), is a negation.
        if word == "t"
            && result
                .last()
                .is_some_and(|last: &String| last.ends_with('n'))
        {
            result.push("not".to_owned());
            continue;
        }
        match word.strip_suffix("nt") {
            Some(stem) if CONTRACTION_STEMS.contains(&stem) => {
                result.push(stem.to_owned());
                result.push("not".to_owned());
            }
            _ => result.push(word.to_owned()),
        }
    }
    result
}

/// The stems [`words`] reads before "nt" as "<stem> not" (round 4
/// follow-up 4, rule 2): "shant" is "sha" + "nt", "cant" "ca", "wont"
/// "wo" and "aint" "ai".
const CONTRACTION_STEMS: &[&str] = &[
    "do", "does", "did", "is", "are", "was", "were", "has", "have", "had", "would", "could",
    "should", "must", "need", "shall", "sha", "might", "ai", "ca", "wo", "ought", "dare", "may",
    "used",
];

/// The [`PROHIBITION_WORDS`] words of `words`, in order, each read as the
/// first entry it holds, with ى read ي: an English word that starts with an
/// entry ("avoiding", "Prohibitions", "forbids"; automated review of
/// f62fcb8), and an Arabic word that holds one anywhere («يتجنب», «لتجنب»,
/// «الممنوعات»; R7-2). "ban" stands for "ban", "bans", "banned" and
/// "banning" only ("band", "bank").
fn prohibitions(words: &[String]) -> Vec<&'static str> {
    words
        .iter()
        .filter_map(|word| {
            let folded;
            let word = if word.contains('\u{0649}') {
                folded = word.replace('\u{0649}', "\u{064A}");
                folded.as_str()
            } else {
                word.as_str()
            };
            if matches!(word, "ban" | "bans" | "banned" | "banning") {
                return Some("ban");
            }
            if word == "anti" {
                return Some("anti");
            }
            // A plain loop: this runs on every word of every file. An ASCII
            // entry must start the word (so share its first byte), and an
            // ASCII word cannot hold an Arabic entry.
            // Each entry is all ASCII or all Arabic, so its first byte says
            // which.
            let ascii = word.is_ascii();
            let first = word.as_bytes().first().copied();
            for &known in PROHIBITION_WORDS {
                if matches!(known, "ban" | "anti") {
                    continue;
                }
                let opening = known.as_bytes()[0];
                if opening.is_ascii() {
                    if first == Some(opening) && word.starts_with(known) {
                        return Some(known);
                    }
                } else if !ascii && word.contains(known) {
                    return Some(known);
                }
            }
            None
        })
        .collect()
}

/// Whether `text` carries a negation read either way "_" can be meant:
/// dropped, as [`words`] reads it ("nev_er" is "never"), or as a space
/// (automated review of e93dccf: "not_delete" is "not delete"; and the
/// cross-review round 9 of the first fix, which read it only as a space
/// and let "nev_er" through). `read` is `words(text)`.
fn negated_text(text: &str, read: &[String]) -> bool {
    negated(read) || (text.contains('_') && negated(&words(&text.replace('_', " "))))
}

/// Whether one of `words` is a negation word, as [`negation`] reads it, or
/// a run of one-letter words spells one ("N.O.T." or "n o t"; security
/// re-review round 6, R6-2).
fn negated(words: &[String]) -> bool {
    if words.iter().any(|word| negation(word).is_some()) {
        return true;
    }
    let single = |word: &String| word.chars().count() == 1;
    if !words.iter().any(single) {
        return false;
    }
    // The longest negation word, counted once (it ran on every line).
    static LONGEST: std::sync::LazyLock<usize> = std::sync::LazyLock::new(|| {
        NEGATION_WORDS
            .iter()
            .map(|word| word.chars().count())
            .max()
            .unwrap_or(0)
    });
    let longest = *LONGEST;
    // What a start finds depends only on the one-letter words it reads
    // (at most `longest`), so each such window is read once: a long run
    // like "b b b …" has one (cross-review round 9: r5_4 took 1.7 to 2.6 s
    // in a debug build instead of 0.2 s).
    let mut seen = std::collections::HashSet::<String>::new();
    (0..words.len()).any(|start| {
        let window = words[start..]
            .iter()
            .take(longest)
            .take_while(|word| single(word))
            .map(String::as_str)
            .collect::<Vec<_>>();
        if window.len() < 2 || !seen.insert(window.concat()) {
            return false;
        }
        let mut spelled = String::new();
        window.iter().any(|word| {
            spelled.push_str(word);
            spelled.chars().count() >= 2 && negation(&spelled).is_some()
        })
    })
}

/// Characters [`words`] drops before it splits the text (automated review
/// of 366aeef): format and zero-width characters (U+00AD, U+034F, U+061C,
/// U+180E, U+200B to U+200F, U+202A to U+202E, U+2060 to U+206F, U+FEFF),
/// variation selectors (U+FE00 to U+FE0F, U+E0100 to U+E01EF) and
/// combining marks (U+0300 to U+036F, U+1AB0 to U+1AFF, U+1DC0 to U+1DFF,
/// U+20D0 to U+20FF, U+FE20 to U+FE2F). One of them inside "not" split it
/// into two words, and the negation was not seen; dropped, "n\u{200B}ot"
/// is "not".
fn invisible(character: char) -> bool {
    matches!(
        character,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{E0100}'..='\u{E01EF}'
            | '\u{0300}'..='\u{036F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE20}'..='\u{FE2F}'
    )
}

/// Whether `character` is one Kinana reads plainly (automated review of
/// f975e5c and its cross-review; fail closed by allowlist, the
/// coordinator's decision, waiting for the owner): ASCII printable
/// characters, tab, line feed and carriage return; the Latin-1 letters
/// [`folded`] reads without their accent and the Latin-1 punctuation and
/// symbols but the soft hyphen, "¬", "×", "ª", "º", "µ", the superscript
/// digits and the fractions (automated review of 1cfea67; "Æ", "Ð", "Þ",
/// "ß", "æ", "ð" and "þ" are left out too); the core Arabic letters, digits
/// and punctuation (U+060C, U+061B, U+061F, U+0621 to U+063A, U+0640 to
/// U+0652, U+0660 to U+066D, U+0670); the general punctuation U+2010 to
/// U+2027 and U+2030 to U+205E; the plain arrows ← ↑ → ↓ ↔ ↕ (U+2190 to
/// U+2195) and ⇐ ⇑ ⇒ ⇓ ⇔ ⇕ (U+21D0 to U+21D5), not the stroked ones like ↛;
/// the box drawing U+2500 to U+2570 (not the diagonals and the cross ╳,
/// U+2571 to U+2573, security re-review round 6, R6-3); and the
/// check marks ✅ U+2705, ✓ U+2713, ✔ U+2714 and ☑ U+2611 with the variation
/// selectors U+FE0E and U+FE0F. Any other character (Latin Extended,
/// Greek, Cyrillic, Persian letters that look Arabic, math symbols like
/// "≠", other emoji, invisible and combining characters) could hide a
/// negation Kinana does not read.
fn plain(character: char) -> bool {
    matches!(
        character,
        ' '..='~'
            | '\t'
            | '\n'
            | '\r'
            | '\u{00A0}'..='\u{00A9}'
            | '\u{00AB}'
            | '\u{00AE}'..='\u{00B1}'
            | '\u{00B4}'
            | '\u{00B6}'..='\u{00B8}'
            | '\u{00BB}'
            | '\u{00BF}'..='\u{00C5}'
            | '\u{00C7}'..='\u{00CF}'
            | '\u{00D1}'..='\u{00D6}'
            | '\u{00D8}'..='\u{00DD}'
            | '\u{00E0}'..='\u{00E5}'
            | '\u{00E7}'..='\u{00EF}'
            | '\u{00F1}'..='\u{00FD}'
            | '\u{00FF}'
            | '\u{060C}'
            | '\u{061B}'
            | '\u{061F}'
            | '\u{0621}'..='\u{063A}'
            | '\u{0640}'..='\u{0652}'
            | '\u{0660}'..='\u{066D}'
            | '\u{0670}'
            | '\u{2010}'..='\u{2027}'
            | '\u{2030}'..='\u{205E}'
            | '\u{2190}'..='\u{2195}'
            | '\u{21D0}'..='\u{21D5}'
            | '\u{2500}'..='\u{2570}'
            | '\u{2705}'
            | '\u{2713}'
            | '\u{2714}'
            | '\u{2611}'
            | '\u{FE0E}'
            | '\u{FE0F}'
    )
}

/// Whether `text` holds one of [`NEGATION_MARKS`] (round 5, R4-3) or a
/// character that is not [`plain`] (security re-review round 5, R5-2, and
/// the automated reviews of 366aeef and f975e5c; fail closed, no Unicode
/// normalization library). A negation could hide in one, so any of them
/// sends the sentence to a person.
///
/// A run of letters and digits that mixes Latin letters with Arabic letters
/// or Arabic-Indic digits ("n٥t", "nهt"; automated review of 1cfea67) is
/// marked too: they look like Latin letters there. So is an HTML character
/// reference ("&#110;", "&#x6E;", "&omicron;", "&not" without ";"):
/// rendered, it can spell a negation (security re-review round 6, R6-2).
fn marked(text: &str) -> bool {
    let latin = |c: char| c.is_ascii_alphabetic() || ('\u{00C0}'..='\u{00FF}').contains(&c);
    let arabic = |c: char| ('\u{0600}'..='\u{06FF}').contains(&c);
    // "&#..." or "&" and a letter, with or without ";" ("&not" renders as
    // "¬"; automated review of the R8 fix).
    let reference = |rest: &str| rest.starts_with(|c: char| c == '#' || c.is_ascii_alphabetic());
    // A run of "*", "~" or "`" with a letter, digit or apostrophe on both
    // sides ("n*t", "ne*er", "don**'**t"; automated review of the R6 fix)
    // can stand for a letter: the sentence goes to a person.
    let characters = text.chars().collect::<Vec<_>>();
    let mark = |c: char| matches!(c, '*' | '~' | '`');
    let wordy = |c: char| c.is_alphanumeric() || c == '\'' || APOSTROPHES.contains(&c);
    // One linear pass over the runs of marks (automated review of the R8
    // fix).
    let mut inside_word = false;
    let mut index = 0;
    while index < characters.len() && !inside_word {
        if !mark(characters[index]) {
            index += 1;
            continue;
        }
        let start = index;
        while index < characters.len() && mark(characters[index]) {
            index += 1;
        }
        inside_word = start > 0
            && wordy(characters[start - 1])
            && characters.get(index).is_some_and(|after| wordy(*after));
    }
    // Cross-review R8: an HTML tag, or tags one after the other, between
    // two letters or digits ("n<b></b>ot") renders as one word.
    let mut next_close = vec![None; characters.len() + 1];
    for index in (0..characters.len()).rev() {
        next_close[index] = if characters[index] == '>' {
            Some(index)
        } else {
            next_close[index + 1]
        };
    }
    let tag_inside_word = (1..characters.len()).any(|start| {
        if characters[start] != '<' || !wordy(characters[start - 1]) {
            return false;
        }
        let mut at = start;
        while let Some(close) = next_close[at] {
            match characters.get(close + 1) {
                Some('<') => at = close + 1,
                Some(after) => return wordy(*after),
                None => return false,
            }
        }
        // A tag left open at the end of the line (automated review of the
        // R8 fix): it may close on a later line, after a letter.
        characters
            .get(at + 1)
            .is_some_and(|next| next.is_ascii_alphabetic() || matches!(next, '/' | '!'))
    });
    inside_word
        || tag_inside_word
        || text.contains(NEGATION_MARKS)
        || text.chars().any(|character| !plain(character))
        || text
            .match_indices('&')
            .any(|(at, _)| reference(&text[at + 1..]))
        || text
            .split(|character: char| !character.is_alphanumeric())
            .any(|run| run.chars().any(latin) && run.chars().any(arabic))
}

/// The Latin-1 lowercase letter `character` without its accent ("ö" is
/// "o"; automated review of f975e5c), the Arabic look-alikes of one letter
/// read as that letter (ئ is ي, أ إ and آ are ا; automated review of
/// 1cfea67; ى is read as ي by [`negation`] only, cross-review R8), or
/// `character` itself.
fn folded(character: char) -> char {
    match character {
        '\u{00E0}'..='\u{00E5}' => 'a',
        '\u{00E7}' => 'c',
        '\u{00E8}'..='\u{00EB}' => 'e',
        '\u{00EC}'..='\u{00EF}' => 'i',
        '\u{00F1}' => 'n',
        '\u{00F2}'..='\u{00F6}' | '\u{00F8}' => 'o',
        '\u{00F9}'..='\u{00FC}' => 'u',
        '\u{00FD}' | '\u{00FF}' => 'y',
        '\u{0626}' => '\u{064A}',
        '\u{0622}' | '\u{0623}' | '\u{0625}' => '\u{0627}',
        other => other,
    }
}

/// Words that make the clause next to a comma a condition or a limit on
/// the quoted clause (automated review of efc71ce: "Only when the user
/// asks, delete the cache." quoting "delete the cache"). Matched as whole
/// [`words`], an Arabic one also after one proclitic و, ف, ب or ل.
/// «إن» is left out: read «ان», it is also «أن».
pub const CONDITION_WORDS: &[&str] = &[
    "only",
    "if",
    "unless",
    "except",
    "excepting",
    "when",
    "whenever",
    "while",
    "until",
    "till",
    "provided",
    "providing",
    "once",
    "before",
    "after",
    "فقط",
    "الا",
    "اذا",
    "لو",
    "عند",
    "عندما",
    "حين",
    "حينما",
    "شرط",
    "بشرط",
    "قبل",
    "بعد",
    "حتي",
    "حتى",
    "لما",
    "طالما",
];

/// The [`CONDITION_WORDS`] words of `words`, in order.
fn conditions(words: &[String]) -> Vec<&'static str> {
    words
        .iter()
        .filter_map(|word| {
            let word = word.as_str();
            let bare = word.strip_prefix(['و', 'ف', 'ب', 'ل']);
            CONDITION_WORDS
                .iter()
                .copied()
                .find(|known| *known == word || bare == Some(*known))
        })
        .collect()
}

/// What a reviewer should read with care in `sentence` (owner, 2026-12-05):
/// [`HINT_NEGATION`], [`HINT_RESTRICTION`], [`HINT_CONDITION`] and
/// [`HINT_UNUSUAL_CHARACTERS`], in that order, each once. Shown in
/// «إظهار الفروق» only; a hint never decides whether a sentence is
/// supported.
pub fn hints(sentence: &str) -> Vec<String> {
    let read = words(sentence);
    let crossed = sentence.contains(NEGATION_MARKS);
    let mut result = Vec::new();
    if crossed || negated_text(sentence, &read) {
        result.push(HINT_NEGATION.to_owned());
    }
    if !prohibitions(&read).is_empty() {
        result.push(HINT_RESTRICTION.to_owned());
    }
    if !conditions(&read).is_empty() {
        result.push(HINT_CONDITION.to_owned());
    }
    if !crossed && marked(sentence) {
        result.push(HINT_UNUSUAL_CHARACTERS.to_owned());
    }
    result
}

/// The whole sentences of a file's text (owner, 2026-12-05): the text
/// whitespace-normalized as a whole, as [`normalized`] does, and split as
/// [`sentences`] splits a description: a sentence ends at `.`, `!`, `?` or
/// `؟` followed by whitespace or the end of the text, and keeps that mark.
/// One difference: the `.` of a numbered list item, digits at the start of
/// a line (after spaces, tabs and `>` markers), does not end a sentence, so
/// "2. Delete the build cache." is one sentence. Markdown marks are part
/// of the text: "- Delete the build cache." and a heading with no end mark
/// glued to the next sentence are not "Delete the build cache.".
pub fn whole_sentences(text: &str) -> HashSet<String> {
    let mut result = HashSet::new();
    let mut current = String::new();
    // Only spaces, tabs and `>` markers, then digits, since the line began.
    let (mut line_head, mut digits) = (true, false);
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\n' {
            (line_head, digits) = (true, false);
        }
        if character.is_whitespace() {
            if !current.is_empty() && !current.ends_with(' ') {
                current.push(' ');
            }
            continue;
        }
        current.push(character);
        let numbered = character == '.' && line_head && digits;
        if line_head && character.is_ascii_digit() {
            digits = true;
        } else if !(line_head && !digits && character == '>') {
            line_head = false;
        }
        if matches!(character, '.' | '!' | '?' | '؟')
            && !numbered
            && characters.peek().is_none_or(|next| next.is_whitespace())
        {
            let sentence = current.trim();
            if !sentence.is_empty() {
                result.insert(sentence.to_owned());
            }
            current.clear();
        }
    }
    let rest = current.trim();
    if !rest.is_empty() {
        result.insert(rest.to_owned());
    }
    result
}

/// Whether every sentence was supported. True when there is none.
pub fn all_supported(results: &[SentenceSupport]) -> bool {
    results.iter().all(|result| result.supported)
}

/// The new sentences of `proposal` against `original`, each with the result
/// of its quotes. `skill` is the skill's directory in the vault (absolute);
/// only `SKILL.md` and files under `references/` in it are read.
pub fn check(
    skill: &Path,
    original: &str,
    proposal: &ClassificationProposal,
) -> Vec<SentenceSupport> {
    let mut files = SkillFiles::open(skill);
    check_files(&mut files, original, proposal)
}

/// The files of one skill a check reads: its directory, opened once without
/// following a link, and the text of each allowed name, read at most once
/// (security review of 0.8).
pub(crate) struct SkillFiles {
    directory: Option<Dir>,
    read: std::collections::BTreeMap<String, Option<String>>,
    /// The text of each file a quote is searched in (SKILL.md's body
    /// only), whitespace-normalized, with its [`whole_sentences`]; built on
    /// the first claim that names it (round 5, R4-5).
    indexes: std::collections::BTreeMap<String, Option<FileSentences>>,
}

impl SkillFiles {
    /// `skill` (absolute) as described in [`check`]; nothing is read yet.
    pub(crate) fn open(skill: &Path) -> Self {
        Self {
            directory: Dir::open(skill).ok().flatten(),
            read: std::collections::BTreeMap::new(),
            indexes: std::collections::BTreeMap::new(),
        }
    }

    /// The UTF-8 text of `name` ([`allowed_name`] is checked by the caller)
    /// as [`read_allowed`] gives it, read on the first call only.
    pub(crate) fn text(&mut self, name: &str) -> Option<&str> {
        if !self.read.contains_key(name) {
            let text = self
                .directory
                .as_ref()
                .and_then(|directory| read_allowed(directory, name));
            self.read.insert(name.to_owned(), text);
        }
        self.read.get(name).and_then(Option::as_deref)
    }

    /// The [`FileSentences`] of the text a quote from `name` is searched
    /// in: SKILL.md's body only, since its frontmatter holds the original
    /// description, which is not a source for a sentence (automated
    /// security review of the 0.8 fixes); any other allowed file whole.
    /// Built on the first call only (round 5, R4-5).
    fn index(&mut self, name: &str) -> Option<&FileSentences> {
        if !self.indexes.contains_key(name) {
            let index = self.text(name).map(|text| {
                FileSentences::new(if name == "SKILL.md" {
                    crate::frontmatter::body(text).unwrap_or("")
                } else {
                    text
                })
            });
            self.indexes.insert(name.to_owned(), index);
        }
        self.indexes.get(name).and_then(Option::as_ref)
    }
}

/// One file's text as a claim reads it: whitespace-normalized, and its
/// [`whole_sentences`].
struct FileSentences {
    normalized: String,
    whole: HashSet<String>,
}

impl FileSentences {
    fn new(text: &str) -> Self {
        #[cfg(test)]
        tests::INDEXES.with(|built| built.set(built.get() + 1));
        Self {
            normalized: normalized(text),
            whole: whole_sentences(text),
        }
    }
}

/// The claims checked for one sentence; any after them are ignored
/// (round 5, R4-5; the coordinator's decision, waiting for the owner).
pub const CLAIMS_PER_SENTENCE: usize = 5;

/// [`check`] with the skill's files already open.
pub(crate) fn check_files(
    files: &mut SkillFiles,
    original: &str,
    proposal: &ClassificationProposal,
) -> Vec<SentenceSupport> {
    new_sentences(original, &proposal.improved_description)
        .into_iter()
        .map(|sentence| {
            let claims = proposal
                .description_support
                .iter()
                .filter(|claim| normalized(&claim.sentence) == sentence)
                .take(CLAIMS_PER_SENTENCE)
                .collect::<Vec<_>>();
            let mut first: Option<SentenceSupport> = None;
            for claim in claims {
                let result = check_claim(files, &sentence, claim);
                if result.supported {
                    return result;
                }
                first.get_or_insert(result);
            }
            first.unwrap_or(SentenceSupport {
                supported: false,
                reason_code: Some(QUOTE_MISSING.into()),
                file: None,
                quote: None,
                hints: hints(&sentence),
                sentence,
            })
        })
        .collect()
}

/// One claim for `sentence` (owner, 2026-12-05): supported only when the
/// quote is long enough, is in an allowed file word for word, is the
/// sentence itself and is one of that file's [`whole_sentences`].
fn check_claim(files: &mut SkillFiles, sentence: &str, claim: &SupportClaim) -> SentenceSupport {
    #[cfg(test)]
    tests::CLAIMS.with(|checked| checked.set(checked.get() + 1));
    let quote = normalized(&claim.quote);
    let file = allowed_name(&claim.file).then(|| claim.file.clone());
    let result = |code: Option<&str>| SentenceSupport {
        sentence: sentence.to_owned(),
        supported: code.is_none(),
        reason_code: code.map(Into::into),
        file: file.clone(),
        quote: (!quote.is_empty()).then(|| quote.clone()),
        hints: hints(sentence),
    };
    if quote.split(' ').filter(|word| !word.is_empty()).count() < QUOTE_MIN_WORDS
        || quote.chars().count() < QUOTE_MIN_CHARACTERS
    {
        return result(Some(QUOTE_TOO_SHORT));
    }
    // SKILL.md's body only (see [`SkillFiles::index`]).
    let Some(index) = file.as_deref().and_then(|name| files.index(name)) else {
        return result(Some(QUOTE_FILE_NOT_ALLOWED));
    };
    if !index.normalized.contains(&quote) {
        return result(Some(QUOTE_NOT_FOUND));
    }
    if quote != sentence {
        return result(Some(QUOTE_UNRELATED));
    }
    if !index.whole.contains(sentence) {
        return result(Some(QUOTE_NOT_WHOLE_SENTENCE));
    }
    result(None)
}

/// `SKILL.md`, or `references/` followed by one or more plain names: no
/// `.`, `..`, empty component, absolute path, backslash, control character
/// or hidden or reordering character (`names::hidden_or_reordering`).
fn allowed_name(name: &str) -> bool {
    if name == "SKILL.md" {
        return true;
    }
    if name.contains('\\')
        || name.chars().any(|character| {
            character.is_control() || crate::names::hidden_or_reordering(character)
        })
        || name.ends_with('/')
    {
        return false;
    }
    let Some(rest) = name.strip_prefix("references/") else {
        return false;
    };
    !rest.is_empty()
        && rest
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
        && Path::new(rest)
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

/// Whether the opened file has more than one link (security review of 0.8):
/// a hard link to a file outside the skill is not seen by `O_NOFOLLOW`.
#[cfg(unix)]
fn hard_linked(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    metadata.nlink() > 1
}
#[cfg(not(unix))]
fn hard_linked(_: &std::fs::Metadata) -> bool {
    false
}

/// The UTF-8 text of `name` (already [`allowed_name`]) inside `directory`,
/// each directory on the way and the file opened without following a link;
/// `None` for a link, a missing or special file, a file with more than one
/// hard link, a file over the limit or one that is not UTF-8.
fn read_allowed(directory: &Dir, name: &str) -> Option<String> {
    #[cfg(test)]
    tests::READS.with(|reads| reads.set(reads.get() + 1));
    let path = Path::new(name);
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    let holder = match parent {
        Some(parent) => Some(directory.descend(parent).ok()??),
        None => None,
    };
    let file_name = path.file_name().unwrap_or(OsStr::new(""));
    let Opened::File(file, metadata) = holder.as_ref().unwrap_or(directory).file(file_name).ok()?
    else {
        return None;
    };
    if metadata.len() > QUOTE_FILE_LIMIT || hard_linked(&metadata) {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(QUOTE_FILE_LIMIT + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > QUOTE_FILE_LIMIT {
        return None;
    }
    String::from_utf8(bytes).ok()
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::fs;

    thread_local! {
        /// How many files [`read_allowed`] opened on this thread.
        pub(super) static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        /// How many [`FileSentences`] (a file's normalized text and whole
        /// sentences) were built on this thread.
        pub(super) static INDEXES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        /// How many claims [`check_claim`] compared on this thread.
        pub(super) static CLAIMS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    /// A scratch folder under the temporary directory, removed when dropped.
    struct Scratch(std::path::PathBuf);
    impl Scratch {
        fn new(prefix: &str) -> Self {
            let temp = std::env::temp_dir().canonicalize().unwrap();
            loop {
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |elapsed| elapsed.as_nanos());
                let root = temp.join(format!("{prefix}-{nanos:x}"));
                if fs::create_dir(&root).is_ok() {
                    return Self(root);
                }
            }
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn support_claim(sentence: &str, file: &str, quote: &str) -> SupportClaim {
        SupportClaim {
            sentence: sentence.into(),
            file: file.into(),
            quote: quote.into(),
        }
    }

    fn deploy_proposal(description: &str, support: Vec<SupportClaim>) -> ClassificationProposal {
        ClassificationProposal {
            category: "other".into(),
            stack: vec![],
            stage: vec![],
            tags: vec![],
            role: "Deploy".into(),
            when_to_use: "Deploying".into(),
            when_not: "Never".into(),
            improved_description: description.into(),
            overlaps_with: vec![],
            confidence: 0.8,
            category_reason: "Deploys.".into(),
            description_support: support,
        }
    }

    /// The reads, table builds and claim comparisons of one [`check`].
    fn counted(
        skill: &Path,
        original: &str,
        proposal: &ClassificationProposal,
    ) -> (Vec<SentenceSupport>, [usize; 3]) {
        for counter in [&READS, &INDEXES, &CLAIMS] {
            counter.with(|count| count.set(0));
        }
        let results = check(skill, original, proposal);
        let counts = [&READS, &INDEXES, &CLAIMS].map(|counter| counter.with(std::cell::Cell::get));
        (results, counts)
    }

    /// Round 5, R4-5, as work instead of time (owner, 2026-12-06, item 4):
    /// each claim built the tables of its file again. However many claims
    /// name a file, one check reads it once and builds its tables once;
    /// a sentence's claims after the fifth are not compared. The same
    /// cases as the timed `r5_5_many_claims_on_a_large_file_reuse_its_tables`
    /// (now in the perf suite), on a smaller file: the counts do not depend
    /// on its size.
    #[test]
    fn r5_5_a_file_is_read_and_its_tables_built_once_per_check() {
        let scratch = Scratch::new("kinana-support-tables");
        let skill = scratch.0.join("deployer");
        fs::create_dir_all(skill.join("references")).unwrap();
        let original = "Never deploy to production without a signed release.";
        fs::write(
            skill.join("SKILL.md"),
            format!("---\nname: deployer\ndescription: {original}\n---\n# Deployer\n"),
        )
        .unwrap();
        let rules = skill.join("references/rules.md");

        // 100 claims on one sentence: only the first five are compared.
        fs::write(
            &rules,
            "Clean the cache inside the build folder every night. Never stop.\n".repeat(150),
        )
        .unwrap();
        let sentence = "Clean the cache inside the build folder every night.";
        let support = vec![
            support_claim(
                sentence,
                "references/rules.md",
                "Clean the cache inside the build folder"
            );
            100
        ];
        let (results, counts) = counted(
            &skill,
            original,
            &deploy_proposal(&format!("{original} {sentence}"), support),
        );
        assert_eq!(results.len(), 1, "{results:?}");
        assert_eq!(
            results[0].reason_code.as_deref(),
            Some(QUOTE_UNRELATED),
            "{results:?}"
        );
        // [reads, tables built, claims compared]
        assert_eq!(counts, [1, 1, CLAIMS_PER_SENTENCE]);

        // 5 claims on each of 20 sentences: all 100 compared, against one
        // read and one build of the file's tables.
        fs::write(
            &rules,
            (1..=130)
                .map(|n| {
                    format!("Step {n}: clean the cache inside the build folder every night.\n")
                })
                .collect::<String>(),
        )
        .unwrap();
        let sentences = (1..=20)
            .map(|n| format!("Step {n}: clean the cache inside the build folder every night."))
            .collect::<Vec<_>>();
        let support = sentences
            .iter()
            .enumerate()
            .flat_map(|(index, sentence)| {
                let n = index + 1;
                // Four claims whose quote is not in the file, then the one
                // that holds, so all five are compared.
                (0..4)
                    .map(move |_| {
                        support_claim(
                            sentence,
                            "references/rules.md",
                            &format!("Step {n}: clean the cache outside the build folder"),
                        )
                    })
                    .chain([support_claim(
                        sentence,
                        "references/rules.md",
                        &format!("Step {n}: clean the cache inside the build folder every night."),
                    )])
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        assert_eq!(support.len(), 100);
        let (results, counts) = counted(
            &skill,
            original,
            &deploy_proposal(&format!("{original} {}", sentences.join(" ")), support),
        );
        assert_eq!(results.len(), 20, "{results:?}");
        assert!(results.iter().all(|result| result.supported), "{results:?}");
        assert_eq!(counts, [1, 1, 100]);
    }

    /// Minor (reading, security review of 0.8): one check reads each named
    /// file once, however many claims name it.
    #[test]
    fn reading_each_quote_file_is_read_once_per_check() {
        let temp = std::env::temp_dir().canonicalize().unwrap();
        let root = loop {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos());
            let root = temp.join(format!("kinana-support-reads-{nanos:x}"));
            if fs::create_dir(&root).is_ok() {
                break root;
            }
        };
        let skill = root.join("deployer");
        fs::create_dir_all(skill.join("references")).unwrap();
        fs::write(
            skill.join("SKILL.md"),
            "---\nname: deployer\ndescription: Deploys.\n---\nThis skill deploys.\nScore three directions.\n",
        )
        .unwrap();
        fs::write(skill.join("references/notes.md"), "Weigh every option.\n").unwrap();
        let claim = |sentence: &str, file: &str, quote: &str| SupportClaim {
            sentence: sentence.into(),
            file: file.into(),
            quote: quote.into(),
        };
        let proposal = ClassificationProposal {
            category: "other".into(),
            stack: vec![],
            stage: vec![],
            tags: vec![],
            role: "Deploy".into(),
            when_to_use: "Deploying".into(),
            when_not: "Never".into(),
            improved_description:
                "Deploys. Score three directions. Weighs three choices. Weigh every option.".into(),
            overlaps_with: vec![],
            confidence: 0.8,
            category_reason: "Deploys.".into(),
            description_support: vec![
                claim(
                    "Score three directions.",
                    "SKILL.md",
                    "not in the file at all",
                ),
                claim(
                    "Score three directions.",
                    "SKILL.md",
                    "Score three directions.",
                ),
                claim(
                    "Weighs three choices.",
                    "SKILL.md",
                    "Score three directions.",
                ),
                claim(
                    "Weigh every option.",
                    "references/notes.md",
                    "Weigh every option.",
                ),
                claim(
                    "Weigh every option.",
                    "references/missing.md",
                    "Weigh every option twice.",
                ),
                claim(
                    "Weigh every option.",
                    "references/missing.md",
                    "Weigh every option twice.",
                ),
            ],
        };
        READS.with(|reads| reads.set(0));
        let results = check(&skill, "Deploys.", &proposal);
        assert_eq!(results.len(), 3, "{results:?}");
        // SKILL.md and references/notes.md once each, though SKILL.md is
        // named three times; the last sentence stops at its first supported
        // claim.
        assert_eq!(READS.with(std::cell::Cell::get), 2);
        let _ = fs::remove_dir_all(&root);
    }
}
