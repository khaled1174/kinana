//! Names from a skill's author (file and folder names) as they are shown in
//! messages. JSON fields that carry a path keep it as it is; a sentence that
//! names it uses this form (owner decision 2026-11-17, sixth round).

/// `text` in the one escape form every name Kinana shows in a message shares:
/// a backslash is doubled, and every character that can make a name look
/// like another or change its line is written as `\u{..}`: control
/// characters, direction marks, line and paragraph separators, invisible and
/// format characters (soft hyphen, zero-width characters and joiners, word
/// joiner, variation selectors, tags, Hangul fillers) and every space other
/// than the plain ASCII one. Letters that merely look alike in other scripts
/// are not escaped; that is outside what a message can settle.
pub fn visible(text: &str) -> String {
    let last = text.chars().count().saturating_sub(1);
    text.chars()
        .enumerate()
        .map(|(n, character)| {
            if character == '\\' {
                "\\\\".to_owned()
            } else if character.is_control()
                || hidden_or_reordering(character)
                // A space at either end is invisible in a list.
                || (character == ' ' && (n == 0 || n == last))
            {
                character.escape_unicode().to_string()
            } else {
                character.to_string()
            }
        })
        .collect()
}

/// `text` as the command line prints it: the last step before a terminal,
/// for whole messages rather than single names. Control characters (a line
/// break, a tab and the carriage return of a CRLF line end excepted),
/// direction controls, line and paragraph separators and invisible
/// characters are written as `\u{..}`; everything else, a backslash
/// included, stays as it is, so text that went through [`visible`] does not
/// change again.
///
/// Joiners and variation selectors stay where writing needs them (joined
/// emoji, Persian, Indic scripts, keycaps), and so do the tags of a flag
/// emoji. JSON is never passed through this.
pub fn terminal(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    let mut rest = text.chars();
    // Whether a joiner, or a variation selector, may follow: at most one of
    // each belongs to a character, so a run of them is hidden text.
    let (mut joins, mut varies) = (false, false);
    while let Some(character) = rest.next() {
        let kept = match character {
            '\n' | '\t' => true,
            '\r' => rest.as_str().starts_with('\n'),
            ' '..='~' => true,
            '\u{200c}' | '\u{200d}' => joins,
            _ if variation_selector(character) => varies,
            _ => !character.is_control() && !hidden_on_a_terminal(character),
        };
        if !kept {
            shown.extend(character.escape_unicode());
            (joins, varies) = (false, false);
            continue;
        }
        shown.push(character);
        if variation_selector(character) {
            varies = false;
        } else {
            joins = !character.is_ascii()
                && !character.is_whitespace()
                && !matches!(character, '\u{200c}' | '\u{200d}');
            // Digits, `#` and `*` start a keycap emoji.
            varies = joins || matches!(character, '0'..='9' | '#' | '*');
        }
        if character == '\u{1f3f4}'
            && let Some(tags) = flag_tags(rest.as_str())
        {
            shown.push_str(tags);
            rest = rest.as_str()[tags.len()..].chars();
        }
    }
    shown
}

fn variation_selector(character: char) -> bool {
    matches!(
        character,
        '\u{180b}'..='\u{180d}' | '\u{180f}' | '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}'
    )
}

/// The tag characters of a flag emoji (England, Scotland, Wales) at the start
/// of `text`: a region code of at most six letters or digits and the closing
/// tag. Any other run of tags is hidden text.
fn flag_tags(text: &str) -> Option<&str> {
    let end = text.find('\u{e007f}')?;
    let region = &text[..end];
    let valid = (1..=6).contains(&region.chars().count())
        && region
            .chars()
            .all(|tag| matches!(tag, '\u{e0030}'..='\u{e0039}' | '\u{e0061}'..='\u{e007a}'));
    valid.then(|| &text[..end + '\u{e007f}'.len_utf8()])
}

/// Unlike [`hidden_or_reordering`], the rule for names, this leaves spaces of
/// other widths and the format characters that are drawn (the Arabic end of
/// ayah and number signs), which ordinary text holds.
fn hidden_on_a_terminal(character: char) -> bool {
    use icu_properties::{CodePointSetData, props::DefaultIgnorableCodePoint};
    matches!(
        character,
        '\u{2028}' | '\u{2029}' | '\u{fff9}'..='\u{fffb}' | '\u{061c}' | '\u{200e}' | '\u{200f}'
            | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
    ) || CodePointSetData::new::<DefaultIgnorableCodePoint>().contains(character)
}

pub(crate) fn hidden_or_reordering(character: char) -> bool {
    use icu_properties::{
        CodePointMapData, CodePointSetData,
        props::{DefaultIgnorableCodePoint, GeneralCategory},
    };
    character != ' '
        && (character.is_whitespace()
            || CodePointSetData::new::<DefaultIgnorableCodePoint>().contains(character)
            || CodePointMapData::<GeneralCategory>::new().get(character) == GeneralCategory::Format
            || matches!(character, '\u{205f}'..='\u{206f}' | '\u{fff0}'..='\u{fffb}'))
}

#[cfg(test)]
mod tests {
    use super::{terminal, visible};

    /// Review 2026-11-17 (sixth round), F3: these passed through unescaped and
    /// made a name display as another.
    #[test]
    fn invisible_and_format_characters_are_escaped() {
        for character in [
            '\u{00ad}',
            '\u{200c}',
            '\u{200d}',
            '\u{2060}',
            '\u{2064}',
            '\u{206a}',
            '\u{034f}',
            '\u{180e}',
            '\u{3164}',
            '\u{fff9}',
            '\u{e0041}',
            '\u{00a0}',
            '\u{2003}',
            '\u{3000}',
            '\u{fe0f}',
            '\u{202e}',
            '\u{2028}',
            '\u{1b}',
        ] {
            let shown = visible(&format!("a{character}b"));
            assert!(!shown.contains(character), "{character:?} -> {shown:?}");
            assert!(shown.starts_with("a\\u{"), "{shown:?}");
        }
        assert_eq!(visible("مهارة a b.txt"), "مهارة a b.txt");
        // Review of 4de5068: a space at either end was invisible.
        assert_eq!(visible(" lead"), "\\u{20}lead");
        assert_eq!(visible("trail "), "trail\\u{20}");
        assert_eq!(visible("a\\b"), "a\\\\b");
    }

    #[test]
    fn terminal_text_keeps_ordinary_writing_byte_for_byte() {
        for text in [
            "one\ntwo\tcolumn\r\nthree \\ C:\\temp",
            "مهارة لمراجعة العقود، بالتشكيل: مُرَاجَعَة ١٢٣ \u{6dd}",
            "می\u{200c}خواهم",
            "क्\u{200d}ष",
            "👩\u{200d}💻 👨\u{200d}👩\u{200d}👧 ❤\u{fe0f}\u{200d}🔥 👩🏽\u{200d}🚀 1\u{fe0f}\u{20e3} 🇸🇦",
            "🏴\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
            "全角\u{3000}空白 no\u{a0}break cafe\u{301}",
            "already shown: \\u{1b}[31m",
        ] {
            assert_eq!(terminal(text), text);
        }
    }

    #[test]
    fn terminal_text_shows_what_would_act_or_hide() {
        for code in (0..=0x9f).filter(|c| !matches!(c, 0x09 | 0x0a | 0x20..=0x7e)) {
            let character = char::from_u32(code).unwrap();
            assert_eq!(
                terminal(&format!("a{character}b")),
                format!("a\\u{{{code:x}}}b")
            );
        }
        for character in [
            '\u{61c}',
            '\u{200e}',
            '\u{200f}',
            '\u{202a}',
            '\u{202e}',
            '\u{2066}',
            '\u{2069}',
            '\u{2028}',
            '\u{2029}',
            '\u{200b}',
            '\u{200c}',
            '\u{200d}',
            '\u{2060}',
            '\u{feff}',
            '\u{ad}',
            '\u{fe0f}',
            '\u{e0041}',
            '\u{e0100}',
            '\u{fff9}',
            '\u{3164}',
        ] {
            let shown = terminal(&format!("a{character}b"));
            assert_eq!(shown, format!("a{}b", character.escape_unicode()));
            assert_eq!(terminal(&shown), shown);
        }
        // Only the first joiner after a letter is writing.
        assert_eq!(terminal("م\u{200d}\u{200d}"), "م\u{200d}\\u{200d}");
        assert_eq!(terminal("❤\u{fe0f}\u{fe0f}"), "❤\u{fe0f}\\u{fe0f}");
        // Tags that are not a flag's region code.
        assert_eq!(terminal("🏴\u{e0041}\u{e007f}"), "🏴\\u{e0041}\\u{e007f}");
        assert_eq!(terminal("end\r"), "end\\u{d}");
    }
}
