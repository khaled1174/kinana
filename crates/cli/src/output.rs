//! The only place the command line writes to a terminal. Text, on standard
//! output and standard error alike, goes through `names::terminal` here,
//! also when it is piped: names, descriptions, file contents, agent answers
//! and Git's own messages come from others. JSON is written as it is.
use kinana_core::names::{terminal, visible};
use kinana_core::{Error, Result};
use serde::Serialize;
use std::{
    io::{self, Write},
    path::Path,
};

pub fn emit<T: Serialize>(value: &T, json: bool, text: &str) -> Result<()> {
    let output = if json {
        serde_json::to_string(value).map_err(|e| Error::new("JSON_ERROR", e.to_string()))?
    } else {
        terminal(text)
    };
    writeln!(io::stdout().lock(), "{output}").map_err(Error::from)
}
/// Untrusted text for one column of a text line: control characters, Unicode
/// line and paragraph separators, and bidirectional embedding, override and
/// isolate controls each become one space, so the text can neither start a
/// line or column, nor drive the terminal, nor reorder its neighbours.
/// JSON output is never passed through this. [`emit`] cleans the rest.
pub fn single_line(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character.is_control()
                || matches!(
                    character,
                    '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
                )
            {
                ' '
            } else {
                character
            }
        })
        .collect()
}
/// A description or title in a list with one line for each skill or bundle:
/// its line breaks become single spaces, so it cannot start another row.
pub fn row(text: &str) -> String {
    text.lines()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
/// A path in text output, in the escape form of every name Kinana shows: a
/// folder can be named with a line break too.
pub fn path(path: &Path) -> String {
    visible(&path.to_string_lossy())
}
/// A warning may name a path or quote a file. Its further lines are indented,
/// so none of them passes for a line of the report itself.
pub fn note(warning: &str) -> String {
    format!("Warning: {}", warning.replace('\n', "\n  "))
}
pub fn warning(message: &str) -> Result<()> {
    write_warning(&mut io::stderr().lock(), message)
}
fn write_warning(out: &mut impl Write, message: &str) -> Result<()> {
    writeln!(out, "{}", terminal(&note(message))).map_err(Error::from)
}
pub fn error(error: &Error, json: bool) {
    if json {
        let value = serde_json::json!({"error": error});
        let _ = writeln!(io::stdout().lock(), "{value}");
    } else {
        let _ = writeln!(io::stderr().lock(), "{}", terminal(&error.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_warning_is_one_clean_entry() {
        let mut out = Vec::new();
        write_warning(&mut out, "a\u{1b}[31mb\u{202e}c\nWarning: forged").unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "Warning: a\\u{1b}[31mb\\u{202e}c\n  Warning: forged\n"
        );
    }

    #[test]
    fn a_row_has_no_line_breaks() {
        assert_eq!(row("one\r\n\ntwo\n three\n"), "one two  three");
        assert_eq!(
            row("مراجعة العقود 👩\u{200d}💻\tx"),
            "مراجعة العقود 👩\u{200d}💻\tx"
        );
    }
}
