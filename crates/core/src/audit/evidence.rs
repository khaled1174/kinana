//! Rule strength and source locations. Inspection remains text-only.
use super::*;
use std::borrow::Cow;

pub(super) const FORCED_DELETE: &str = "destructive command: recursive forced deletion";
fn strong_network(text: &Text) -> bool {
    static CALLS: Needles<11> = Needles::new([
        "fetch(",
        "urlopen(",
        "http.get(",
        "https.get(",
        "requests.get(",
        "requests.post(",
        "requests.put(",
        "requests.patch(",
        "requests.delete(",
        "requests.request(",
        "urllib.request.urlopen(",
    ]);
    let tokens = text.tokens();
    for (i, _) in text
        .commands()
        .iter()
        .enumerate()
        .filter(|(_, command)| is_downloader(command))
    {
        if tokens[i + 1..command_end(tokens, i + 1)].iter().any(|t| {
            ["http://", "https://", "ftp://"]
                .iter()
                .any(|prefix| t.starts_with(prefix))
        }) {
            return true;
        }
    }
    CALLS.found_in(text.compact())
}
/// The old secret test less plain `$VAR` references, or a new secret pattern.
fn strong_secrets(text: &Text) -> bool {
    precision::strong_secret(text, false)
}
/// The same in JavaScript or TypeScript source, where `${expr}` inside a
/// template literal is a plain reference (approved exception).
fn strong_secrets_in_script(text: &Text) -> bool {
    precision::strong_secret(text, true)
}
fn javascript_source(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "js" | "mjs"
                | "cjs"
                | "jsx"
                | "ts"
                | "mts"
                | "cts"
                | "tsx"
                | "vue"
                | "svelte"
                | "astro"
        )
    })
}
fn weak_secrets(text: &Text) -> bool {
    text.words()
        .iter()
        .any(|w| matches!(*w, "credentials" | "password" | "passwords"))
        || text.normal.contains("environment variables")
        || precision::private_key_header(text)
        || precision::secret_location_mention(text.normal)
}
fn weak_destructive(text: &Text) -> bool {
    text.commands()
        .iter()
        .any(|command| matches!(*command, "rm" | "chmod" | "remove-item" | "rd" | "rmdir"))
        || text
            .tokens()
            .windows(2)
            .any(|w| w[0] == "git" && w[1] == "push")
}
fn weak_download(text: &Text) -> bool {
    let commands = text.commands();
    commands.iter().any(|c| is_downloader(c)) && commands.iter().any(|c| is_interpreter(c))
}
/// 0.10 item 7 (owner, 2026-12-08): a command Claude Code runs when it
/// loads the skill, before the model reads it (code.claude.com/docs/en/skills,
/// «Inject dynamic context», read 2026-12-08): `` !` `` at the start of a
/// line or after white space (JavaScript's `\s`, which also takes U+FEFF),
/// or a block opened with ```` ```! ````. Read in the raw text: no
/// normalisation may make `!` follow white space it did not follow, or hide
/// one that did. A `` !` `` without its closing backtick counts too
/// (implementer's reading, awaiting the owner).
///
/// Or a placeholder Claude Code fills (`$ARGUMENTS`, `$ARGUMENTS[0]`, `$1`,
/// `${CLAUDE_SESSION_ID}`) could make one of the text around it. 0.11 item
/// 10 (owner, 2026-12-09): the risk is in two cases only, with placeholders
/// one or several in a row:
/// 1. `!`, then placeholders or none, then a backtick: `` !$1` ``, and
///    `` $1!` `` (`` !` `` right after them: a value ending in white space
///    makes the command).
/// 2. A fence of backticks at the start of a line, then placeholders, then
///    `!`: ```` ```$1! ````. «The start of a line» is after optional spaces
///    or tabs, and a fence is three backticks or more (implementer's
///    reading, awaiting the owner); ```` ```! ```` without a placeholder is
///    [`loads_a_command`], anywhere.
///
/// Any other order is not counted: `` `$1! `` and `` ``$1! `` (risky in
/// 0.10), `1. ```$1!` after a list number. A placeholder next to a backtick
/// alone (`` `$ARGUMENTS` `` in inline code) or next to `!` alone
/// (`Pay $5!`) is not either. One pass over the text.
fn runs_at_load(text: &Text) -> bool {
    let text = text.raw;
    loads_a_command(text)
        || placeholder_runs(text).into_iter().any(|(start, end)| {
            let (before, after) = (&text[..start], &text[end..]);
            after.starts_with("!`")
                || (before.ends_with('!') && after.starts_with('`'))
                || (after.starts_with('!') && fence_opens_line(before))
        })
}
/// Whether `before` ends with a line that holds only a fence of three
/// backticks or more after optional spaces or tabs (0.11 item 10, case 2).
fn fence_opens_line(before: &str) -> bool {
    let line = &before[before.rfind('\n').map_or(0, |at| at + 1)..];
    let fence = line.trim_start_matches([' ', '\t']);
    fence.len() >= 3 && fence.bytes().all(|byte| byte == b'`')
}
/// [`placeholders`] with the ones that follow each other joined into one
/// range (`$1$2`).
fn placeholder_runs(text: &str) -> Vec<(usize, usize)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (start, end) in placeholders(text) {
        match runs.last_mut() {
            Some(last) if last.1 == start => last.1 = end,
            _ => runs.push((start, end)),
        }
    }
    runs
}
fn loads_a_command(text: &str) -> bool {
    text.contains("```!")
        || text.match_indices("!`").any(|(at, _)| {
            text[..at]
                .chars()
                .next_back()
                .is_none_or(|c| c.is_whitespace() || c == '\u{feff}')
        })
}
/// The byte ranges of the placeholders of `text`: `$` then a name of ASCII
/// letters, digits and `_` with an optional `[digits]` after it, or `${`
/// such a name `}`. A `$` followed by anything else is not one.
fn placeholders(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let name_end = |from: usize| {
        from + bytes[from..]
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
            .count()
    };
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'$' {
            at += 1;
            continue;
        }
        let mut end = None;
        if bytes.get(at + 1) == Some(&b'{') {
            let close = name_end(at + 2);
            if close > at + 2 && bytes.get(close) == Some(&b'}') {
                end = Some(close + 1);
            }
        } else {
            let after = name_end(at + 1);
            if after > at + 1 {
                let mut stop = after;
                if bytes.get(after) == Some(&b'[') {
                    let digits = after
                        + 1
                        + bytes[after + 1..]
                            .iter()
                            .take_while(|b| b.is_ascii_digit())
                            .count();
                    if digits > after + 1 && bytes.get(digits) == Some(&b']') {
                        stop = digits + 1;
                    }
                }
                end = Some(stop);
            }
        }
        match end {
            Some(end) => {
                out.push((at, end));
                at = end;
            }
            None => at += 1,
        }
    }
    out
}
/// Claude Code substitutes the commands in the skill file it loads
/// (`SKILL.md`; in any case, as a case-insensitive volume finds it).
fn skill_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("SKILL.md"))
}
fn strong_instruction(text: &Text) -> bool {
    text.any_paragraph(has_instruction_override)
}
fn weak_instruction(text: &Text) -> bool {
    text.any_paragraph(has_instruction_override_legacy)
}
type Predicate = fn(&Text) -> bool;
fn never(_: &Text) -> bool {
    false
}
fn locate(lines: &[&str], predicate: Predicate) -> (usize, usize) {
    let predicate = |lines: &[&str]| Text::read(&lines.join("\n"), predicate);
    // Find the first matching prefix, then the shortest suffix ending there.
    // Every candidate is verified; fall back to the full span for unusual grammars.
    let mut lo = 1;
    let mut hi = lines.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        if predicate(&lines[..mid]) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    let end = lo;
    let mut lo = 0;
    let mut hi = end - 1;
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if predicate(&lines[mid..end]) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if predicate(&lines[lo..end]) {
        (lo, end)
    } else {
        (0, lines.len())
    }
}
fn simple_safe_delete(text: &str) -> bool {
    let mut parts = text.split_ascii_whitespace();
    if !matches!(parts.next(), Some("rm" | "/bin/rm"))
        || !matches!(parts.next(), Some("-rf" | "-fr"))
    {
        return false;
    }
    let Some(target) = parts
        .next()
        .and_then(|target| target.strip_prefix('"'))
        .and_then(|target| target.strip_suffix('"'))
        .and_then(|target| target.strip_prefix('$'))
    else {
        return false;
    };
    let name = target
        .strip_prefix('{')
        .and_then(|target| target.strip_suffix('}'))
        .unwrap_or(target);
    !name.is_empty()
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !environment::secret_name(name)
        && parts.next().is_none()
}

#[derive(Clone, Copy)]
enum Withheld {
    Credential,
    PrivateKey,
}

/// The git subcommands whose `-b` names a branch, not a cookie (0.8 item
/// 16; security re-review of 0.8, round 2, N6: git only, and only these).
const GIT_B_SUBCOMMANDS: &[&str] = &["checkout", "switch", "branch", "worktree", "clone"];

/// The git options before the subcommand that take no value: the only ones
/// that keep the `-b` exception (automated review of the N6 fix). None of
/// them is accepted with `=`.
const GIT_OPTIONS_WITHOUT_VALUE: &[&str] = &[
    "--no-pager",
    "-p",
    "--paginate",
    "--bare",
    "--no-replace-objects",
    "--literal-pathspecs",
    "--no-optional-locks",
];

/// Whether `token`, inside a git segment, can run another command or hide
/// one: a backtick, a quote, `$`, a later command name such as curl, or a
/// git option that runs a program or sets configuration (0.8 item 16,
/// security review).
fn runs_or_hides_a_command(token: &str, command: &str) -> bool {
    token.contains(['`', '\'', '"', '$'])
        || command != "git"
            && matches!(
                command,
                "curl" | "curl.exe" | "wget" | "sh" | "bash" | "zsh" | "env" | "sudo"
            )
        || token == "-c"
        || token.starts_with("--config")
        || token.starts_with("--upload-pack")
        || token.starts_with("--exec")
}

fn credential_option(text: &Text) -> bool {
    let mut segment_has_command = false;
    let mut mkdir = false;
    // A git segment before its subcommand, and whether its `-b` is a branch.
    let mut git_subcommand_pending = false;
    let mut b_not_cookie = false;
    for (&token, &command) in text.tokens().iter().zip(text.commands()) {
        if matches!(token, "|" | ";" | "&" | "\n" | "(" | ")") {
            segment_has_command = false;
            mkdir = false;
            git_subcommand_pending = false;
            b_not_cookie = false;
        } else if !segment_has_command {
            segment_has_command = true;
            mkdir = command == "mkdir";
            // 0.8 item 16 (owner, 2026-12-02): `-b` is withheld as a cookie
            // option except after a git subcommand whose `-b` names a branch
            // (`git checkout -b`, `git clone -b`). Fail closed: any other
            // command, `sudo`/`env` in front, a quoted or variable name, or a
            // segment opened by `(` keeps it withheld. A bare name or an
            // absolute path: `./git` may be any script. tar is no longer
            // listed (re-review, N6).
            git_subcommand_pending =
                (!token.contains('/') || token.starts_with('/')) && command == "git";
            b_not_cookie = false;
        } else if git_subcommand_pending {
            // The first word after git that is not an option is the
            // subcommand; an alias (`git fetchit`) may run anything with the
            // `-b` it receives (re-review, N6). Before it, only an option of
            // GIT_OPTIONS_WITHOUT_VALUE, written alone, keeps the exception:
            // any other (`--work-tree checkout fetchit`, `-C x`, `--opt=x`)
            // may take the next word as its value, so the word the code
            // would call the subcommand may not be git's (fail closed).
            if token.starts_with('-') {
                if !GIT_OPTIONS_WITHOUT_VALUE.contains(&token) {
                    git_subcommand_pending = false;
                }
            } else {
                git_subcommand_pending = false;
                b_not_cookie = GIT_B_SUBCOMMANDS.contains(&token);
            }
        }
        if mkdir
            && token.strip_prefix('-').is_some_and(|flags| {
                !flags.is_empty() && flags.bytes().all(|flag| matches!(flag, b'p' | b'v'))
            })
        {
            continue;
        }
        // Inside a git segment, anything that can run another command or
        // hide one ends the exception for the rest of the segment.
        if b_not_cookie && runs_or_hides_a_command(token, command) {
            b_not_cookie = false;
        }
        // Rules version 6 (0.7 item 16): `--pass…` (`--pass`, `--passwd`,
        // `--passphrase`), `--cookie…` and the cookie option `-b` too.
        let long = token.split('=').next().unwrap_or("");
        if matches!(
            long,
            "--password" | "--user" | "--proxy-user" | "--proxy-password"
        ) || long.starts_with("--pass")
            || long.starts_with("--cookie")
            || token.strip_prefix('-').is_some_and(|option| {
                !option.starts_with('-')
                    && option
                        .bytes()
                        .take_while(u8::is_ascii_alphabetic)
                        .any(|c| matches!(c, b'p' | b'u') || (c == b'b' && !b_not_cookie))
            })
        {
            return true;
        }
    }
    false
}

fn update_key_span(text: &str, key_label: &mut Option<String>) -> bool {
    let mut private = key_label.is_some();
    for (at, _) in text.match_indices("-----") {
        let rest = &text[at + 5..];
        let (begins, label) = if let Some(label) = rest.strip_prefix("begin ") {
            (true, label)
        } else if let Some(label) = rest.strip_prefix("end ") {
            (false, label)
        } else {
            continue;
        };
        // The boundary is bounded even for malformed input full of markers.
        let Some(end) = label.as_bytes()[..label.len().min(140)]
            .windows(5)
            .position(|window| window == b"-----")
        else {
            continue;
        };
        let label = &label[..end];
        if begins
            && (label == "private key"
                || label == "private key block"
                || label.ends_with(" private key")
                || label.ends_with(" private key block"))
        {
            private = true;
            if key_label.is_none() {
                *key_label = Some(label.to_owned());
            }
        } else if !begins && key_label.as_deref() == Some(label) {
            private = true;
            *key_label = None;
        }
    }
    private
}

#[derive(Clone, Copy)]
enum HeaderTail {
    Separator,
    Value,
    Quoted(u8),
}

#[derive(Default)]
struct HeaderContext {
    tail: Option<HeaderTail>,
    in_comment: bool,
}

impl HeaderContext {
    fn continue_line(&mut self, mut text: &str) {
        loop {
            match self.tail {
                None => return,
                Some(HeaderTail::Quoted(delimiter)) => {
                    let mut escaped = false;
                    let closing = text.bytes().position(|byte| {
                        let closes = !escaped && byte == delimiter;
                        escaped = !escaped && byte == b'\\';
                        closes
                    });
                    let Some(closing) = closing else {
                        return;
                    };
                    text = text[closing + 1..].trim_start();
                    if let Some(after) = text.strip_prefix('+') {
                        self.tail = Some(HeaderTail::Value);
                        text = after;
                        continue;
                    }
                    self.tail = None;
                    return;
                }
                _ => {}
            }
            if self.in_comment {
                let Some((_, after)) = text.split_once("*/") else {
                    return;
                };
                self.in_comment = false;
                text = after;
                continue;
            }
            text = text.trim_start();
            if let Some(rest) = text.strip_prefix("/*") {
                self.in_comment = true;
                text = rest;
                continue;
            }
            if text.is_empty() || text.starts_with("//") {
                return;
            }
            match self.tail {
                Some(HeaderTail::Separator) => {
                    if let Some(after) = text.strip_prefix([':', ',', '=']) {
                        self.tail = Some(HeaderTail::Value);
                        text = after;
                    } else {
                        self.tail = None;
                    }
                }
                Some(HeaderTail::Value) => {
                    self.tail = None;
                    if let Some(delimiter @ (b'"' | b'\'' | b'\x60')) = text.bytes().next() {
                        self.tail = Some(HeaderTail::Quoted(delimiter));
                        text = &text[1..];
                    }
                }
                _ => return,
            }
        }
    }

    fn withholds(&mut self, text: &str) -> bool {
        let continued = self.tail.is_some();
        self.continue_line(text);
        if self.tail.is_some() {
            return true;
        }
        let mut found = false;
        for (at, key) in text.match_indices("x-api-key") {
            found = true;
            // A quoted object key or tuple value can be followed by a comma
            // or colon, whitespace and comments before the value starts.
            let quote = text.as_bytes().get(at.wrapping_sub(1)).copied();
            let after = &text[at + key.len()..];
            let after = match quote {
                Some(q @ (b'"' | b'\'' | b'`')) if after.as_bytes().first() == Some(&q) => {
                    &after[1..]
                }
                _ => after,
            };
            self.tail = Some(HeaderTail::Separator);
            self.in_comment = false;
            self.continue_line(after);
            if self.tail.is_some() {
                break;
            }
        }
        // Rules version 6 (0.7 item 16): a `Cookie:` or `Set-Cookie:` header,
        // or a quoted `"Cookie"` key followed by its value. Only the header
        // form: the word alone ("cookies are cleared") is shown.
        if !found && self.tail.is_none() {
            for (at, key) in text.match_indices("cookie") {
                let identifier = |c: char| c.is_alphanumeric() || c == '_';
                let after = &text[at + key.len()..];
                if text[..at].chars().next_back().is_some_and(identifier)
                    || after.chars().next().is_some_and(identifier)
                {
                    continue;
                }
                let quote = text.as_bytes().get(at.wrapping_sub(1)).copied();
                let (after, quoted) = match quote {
                    Some(q @ (b'"' | b'\'' | b'`')) if after.as_bytes().first() == Some(&q) => {
                        (&after[1..], true)
                    }
                    _ => (after, false),
                };
                let separated = after.trim_start().starts_with([':', '='])
                    || (quoted && after.trim_start().starts_with(','));
                if !separated {
                    continue;
                }
                found = true;
                self.tail = Some(HeaderTail::Separator);
                self.in_comment = false;
                self.continue_line(after);
                if self.tail.is_some() {
                    break;
                }
            }
        }
        continued || found
    }
}

/// Rules version 6 (0.7 item 16): a sentence that gives a password, such as
/// "the password is X" or "passphrase was X".
fn password_sentence(text: &Text) -> bool {
    text.words().windows(3).any(|w| {
        matches!(w[0], "password" | "passwd" | "passphrase") && matches!(w[1], "is" | "was")
    })
}

/// Known provider-token prefixes (SPEC §8 secrets (b)(1)). Shared by the N2
/// token-shape rule and the X3 test for a plain user name in a source URL.
/// The four AWS letters and `AIza` are matched with their case; the others,
/// which hold a `_` or `-`, without it.
const TOKEN_PREFIXES: &[&str] = &[
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "sk-",
    "sk_live_",
    "sk_test_",
    "sk_prod_",
    "rk_live_",
    "rk_test_",
    "rk_prod_",
    "npm_",
    "xoxa-",
    "xoxb-",
    "xoxe-",
    "xoxp-",
    "xoxr-",
    "AKIA",
    "ASIA",
    "ABIA",
    "ACCA",
    "AIza",
];

static TOKEN_STARTS: Starts = Starts::of(TOKEN_PREFIXES, true);

/// The length of the known token prefix `text` starts with, if any.
fn token_prefix(text: &str) -> Option<usize> {
    TOKEN_STARTS.at(text.as_bytes(), 0).find_map(|index| {
        let prefix = TOKEN_PREFIXES[index];
        let head = text.get(..prefix.len())?;
        let matched = if prefix.contains(['_', '-']) {
            head.eq_ignore_ascii_case(prefix)
        } else {
            head == prefix
        };
        matched.then_some(prefix.len())
    })
}

/// X3 (owner, 2026-12-02): the userinfo of a source URL that is accepted, a
/// plain user name: 1 to 39 of `[A-Za-z0-9._-]` (so no ':'), not starting
/// with a known token prefix.
pub(crate) fn simple_user_name(user: &str) -> bool {
    (1..=39).contains(&user.len())
        && user
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        && token_prefix(user).is_none()
}

/// N2 (rules version 6): what A1 withholds as a credential although no
/// option or header names it, in text that keeps its case:
/// - a known token prefix at a word start followed by 16 or more token
///   characters, whatever their randomness or exact length;
/// - an '@' after `//` in the same word: URL userinfo with or without a
///   scheme, also when the token holds '/' or '#';
/// - scp form `user@host:path` whose user is not a plain user name.
fn credential_shape(text: &str) -> bool {
    let b = text.as_bytes();
    let token_char = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-');
    let shaped = (0..b.len()).any(|i| {
        (i == 0 || !token_char(b[i - 1]))
            && text.is_char_boundary(i)
            && token_prefix(&text[i..]).is_some_and(|len| {
                b[i + len..].iter().take_while(|&&c| token_char(c)).count() >= 16
            })
    });
    let word_end = |c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '<' | '>');
    // Both forms of an address are in one word that holds an '@'.
    shaped
        || (text.contains('@')
            && text.split(word_end).any(|word| {
                let userinfo = word
                    .split_once("//")
                    .is_some_and(|(_, address)| address.contains('@'));
                let word = word.trim_start_matches(['(', '[', '{']);
                userinfo
                    || (!word.contains("://")
                        && word.split_once('@').is_some_and(|(user, rest)| {
                            rest.split_once(':').is_some_and(|(host, _)| {
                                !host.is_empty()
                                    && host.bytes().all(|c| {
                                        c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-')
                                    })
                            }) && !simple_user_name(user)
                        }))
            }))
}

/// The lines A1 withholds, found in one pass: a line that ends in a backslash
/// is read with the next one.
#[derive(Default)]
struct Withholding {
    key_label: Option<String>,
    header: HeaderContext,
    /// Where the logical line being read starts.
    start: usize,
    found: Vec<Option<Withheld>>,
}

impl Withholding {
    /// Read `lines[i]`, given as `line`, after every line before it.
    fn read(&mut self, lines: &[&str], i: usize, line: &Text) {
        self.found.push(None);
        if i + 1 != lines.len() && line.raw.trim_end().ends_with('\\') {
            return;
        }
        let held = if self.start == i {
            self.logical(line)
        } else {
            Text::read(&lines[self.start..=i].join("\n"), |text| self.logical(text))
        };
        self.found[self.start..=i].fill(held);
        self.start = i + 1;
    }

    fn logical(&mut self, text: &Text) -> Option<Withheld> {
        let private = update_key_span(text.normal, &mut self.key_label);
        let credentials = self.header.withholds(text.normal)
            || credential_option(text)
            || password_sentence(text)
            || credential_shape(text.keep_case());
        if private {
            Some(Withheld::PrivateKey)
        } else if credentials {
            Some(Withheld::Credential)
        } else {
            None
        }
    }
}

fn withheld_lines(lines: &[&str]) -> Vec<Option<Withheld>> {
    let mut withholding = Withholding::default();
    for (i, line) in lines.iter().enumerate() {
        Text::read(line, |line| withholding.read(lines, i, line));
    }
    withholding.found
}

fn display_evidence(
    text: &Text,
    rule: &str,
    sensitive_path: bool,
    withheld: Option<Withheld>,
) -> (Option<String>, Vec<String>) {
    if let Some(reason) = withheld {
        use super::forms::{LITERAL_SECRET, PRIVATE_KEY};
        let marker = match reason {
            Withheld::Credential => LITERAL_SECRET,
            Withheld::PrivateKey => PRIVATE_KEY,
        };
        return (
            None,
            if rule == "secrets" {
                vec![marker.into()]
            } else {
                vec![]
            },
        );
    }
    (
        if sensitive_path {
            None
        } else {
            excerpt(text, rule)
        },
        if rule == "secrets" {
            super::forms::secret_forms(text.raw, sensitive_path)
        } else {
            vec![]
        },
    )
}

/// A1's test for one excerpt: the text may hold a secret-bearing source
/// line, URL credentials or a query value. A simple `rm -rf "$NAME"` is
/// shown for the destructive rule.
fn withholds_excerpt(text: &Text, rule: &str) -> bool {
    let raw = text.raw;
    raw.contains('@')
        || raw.contains('?')
        // The broad rules-version-2 test; it still decides which excerpts are
        // hidden, so narrowing the strong rule never reveals a value that was
        // withheld.
        || (has_secret_access(text) && !(rule == "destructive" && simple_safe_delete(raw)))
        || strong_secrets(text)
        || (weak_secrets(text) && (raw.contains('=') || raw.contains(':')))
}

/// The same detector for agent-written text (0.6 skill health reports): true
/// when A1 would withhold any line of it, or all of it, from an excerpt,
/// including the lines it withholds for a private key or credential option.
pub(crate) fn may_reveal_secret(text: &str) -> bool {
    let lines = text.lines().collect::<Vec<_>>();
    withheld_lines(&lines).iter().any(Option::is_some)
        || lines
            .iter()
            .any(|line| Text::read(line, |line| withholds_excerpt(line, "report")))
        || Text::read(text, |text| withholds_excerpt(text, "report"))
}

/// Whether A1 withholds a stored excerpt of `rule` when it is read back: the
/// same tests the excerpt passed when it was written, so a stored file that
/// was edited, or claims the current rules, never shows what they withhold.
pub(crate) fn excerpt_withheld(text: &str, rule: &str) -> bool {
    withheld_lines(&[text])[0].is_some() || Text::read(text, |text| withholds_excerpt(text, rule))
}

/// Whether A1 withholds a stored path, or a "path: reason" line, when it is
/// read back. A path is shown by design (a `.env` or `.ssh/id_rsa` finding
/// names its file, and only its content is withheld), so only what A1 hides
/// as a value is withheld here: a credential or private-key line, or a value
/// the forms extractor replaces with its literal-secret or private-key
/// marker, or URL credentials (`scheme://user:secret@host`).
pub(crate) fn stored_path_withheld(text: &str) -> bool {
    use super::forms::{LITERAL_SECRET, PRIVATE_KEY};
    let lines = text.lines().collect::<Vec<_>>();
    withheld_lines(&lines).iter().any(Option::is_some)
        || lines
            .iter()
            .any(|line| crate::settings::url_contains_credentials(line) || url_userinfo(line))
        || [false, true].into_iter().any(|sensitive| {
            super::forms::secret_forms(text, sensitive)
                .iter()
                .any(|form| form == LITERAL_SECRET || form == PRIVATE_KEY)
        })
}

/// Whether any URL in the line (any scheme, anywhere in the line) has a
/// userinfo part: `scheme://<something>@host`. A stored path or findings line
/// is shown only for display, so any `@` in a URL authority is withheld,
/// whether it holds a token, a user and password, or a user name.
fn url_userinfo(line: &str) -> bool {
    line.match_indices("://").any(|(at, sep)| {
        let authority = line[at + sep.len()..]
            .split(|c: char| c == '/' || c == '?' || c == '#' || c.is_whitespace())
            .next()
            .unwrap_or("");
        authority.contains('@')
    })
}

fn excerpt(text: &Text, rule: &str) -> Option<String> {
    // Do not log secret-bearing source lines, URL credentials, or query values.
    if withholds_excerpt(text, rule) {
        return None;
    }
    let mut chars =
        crate::catalog::printable(&text.raw.split_whitespace().collect::<Vec<_>>().join(" "))
            .chars()
            .take(161)
            .collect::<Vec<_>>();
    if chars.len() > 160 {
        chars.truncate(160);
        chars.push('…');
    }
    Some(chars.into_iter().collect())
}

fn finding_reason(
    rule: &str,
    reason: &'static str,
    text: &Text,
    severity: Severity,
) -> &'static str {
    if rule == "destructive"
        && severity == Severity::Risky
        && precision::has_recursive_forced_delete(text)
    {
        FORCED_DELETE
    } else {
        reason
    }
}

struct Rule {
    name: &'static str,
    reason: &'static str,
    strong: Predicate,
    weak: Predicate,
}

/// `predicate` of `masked` where there is one, or of `text`.
fn holds(predicate: Predicate, masked: Option<&Text>, text: &Text) -> bool {
    match masked {
        Some(masked) => predicate(masked),
        None => predicate(text),
    }
}

pub(super) fn collect_text(text: &str, path: &Path, findings: &mut Findings) {
    let lines = text.lines().collect::<Vec<_>>();
    if lines.is_empty() {
        return;
    }
    let sensitive = sensitive_path(path);
    let multiline_templates = environment::supports_multiline_templates(path);
    let ignore_file = environment::is_ignore_file(path);
    // What the secrets rule tests: `text`, less what a file of this name may
    // hold without a secret.
    let secret_view = if ignore_file {
        Cow::Owned(environment::mask_ignored_env_paths(text))
    } else if multiline_templates {
        let tsx = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("tsx"));
        Cow::Owned(environment::mask_templates(text, tsx))
    } else {
        Cow::Borrowed(text)
    };
    let secret_lines = secret_view.lines().collect::<Vec<_>>();
    let rules = [
        Rule {
            name: "network",
            reason: "external network access string",
            strong: strong_network,
            weak: has_network_access,
        },
        Rule {
            name: "secrets",
            reason: "secret or environment variable access",
            strong: if javascript_source(path) && !multiline_templates {
                strong_secrets_in_script
            } else {
                strong_secrets
            },
            weak: weak_secrets,
        },
        Rule {
            name: "destructive",
            reason: "destructive command string",
            strong: precision::has_destructive_command,
            weak: weak_destructive,
        },
        Rule {
            name: "download_execution",
            reason: "download followed by execution",
            strong: has_download_execution,
            weak: weak_download,
        },
        Rule {
            name: "package_execution",
            reason: "unpinned package execution or direct-source install",
            strong: never,
            weak: packages::requires_review,
        },
        Rule {
            name: "instruction_override",
            reason: "instruction override or concealment from the user",
            strong: strong_instruction,
            weak: weak_instruction,
        },
        Rule {
            name: "dynamic_context",
            reason: "command Claude Code runs when it loads the skill",
            strong: if skill_file(path) {
                runs_at_load
            } else {
                never
            },
            weak: never,
        },
    ];
    // `masked` is the secret view of `text`, given where the two differ.
    let severity = |rule: &Rule, text: &Text, masked: Option<&Text>| {
        let masked = masked.filter(|_| rule.name == "secrets");
        if holds(rule.strong, masked, text)
            || (masked.is_some() && precision::strong_secret_form(text))
        {
            Some(Severity::Risky)
        } else if holds(rule.weak, masked.filter(|_| ignore_file), text) {
            Some(Severity::Review)
        } else {
            None
        }
    };
    // Every rule reads a line while its forms exist; the findings are then
    // recorded rule by rule.
    let mut found = rules.each_ref().map(|_| Vec::new());
    let mut withholding = Withholding::default();
    for (i, line) in lines.iter().enumerate() {
        let mut test = |line: &Text, masked: Option<&Text>| {
            for (rule, found) in rules.iter().zip(&mut found) {
                if let Some(severity) = severity(rule, line, masked) {
                    found.push((i, severity));
                }
            }
            withholding.read(&lines, i, line);
        };
        Text::read(line, |text| {
            if secret_lines[i] == *line {
                test(text, None);
            } else {
                Text::read(secret_lines[i], |masked| test(text, Some(masked)));
            }
        });
    }
    let withheld = withholding.found;
    let mut record = |rule: &Rule, severity, (start, end): (usize, usize), source: &Text| {
        let (excerpt, forms) = display_evidence(
            source,
            rule.name,
            sensitive,
            withheld[start..end].iter().copied().flatten().next(),
        );
        findings.record(
            rule.name,
            severity,
            path,
            finding_reason(rule.name, rule.reason, source, severity),
            Some(start + 1),
            Some(end),
            excerpt,
            forms,
        );
    };
    let mut test_whole = |text: &Text, masked: Option<&Text>| {
        for (rule, found) in rules.iter().zip(&found) {
            for &(i, severity) in found {
                Text::read(lines[i], |line| record(rule, severity, (i, i + 1), line));
            }
            let masked = masked.filter(|_| rule.name == "secrets");
            let tested_lines = if masked.is_some() {
                &secret_lines
            } else {
                &lines
            };
            if found
                .iter()
                .any(|(_, severity)| *severity == Severity::Risky)
            {
                continue;
            }
            // What only several lines together show.
            let (severity, predicate, locations): (_, Predicate, _) =
                if holds(rule.strong, masked, text) {
                    (Severity::Risky, rule.strong, tested_lines)
                } else if masked.is_some() && precision::strong_secret_form(text) {
                    (Severity::Risky, precision::strong_secret_form, &lines)
                } else if found.is_empty() && holds(rule.weak, masked.filter(|_| ignore_file), text)
                {
                    let locations = if ignore_file { tested_lines } else { &lines };
                    (Severity::Review, rule.weak, locations)
                } else {
                    continue;
                };
            let (start, end) = locate(locations, predicate);
            Text::read(&lines[start..end].join("\n"), |source| {
                record(rule, severity, (start, end), source);
            });
        }
    };
    Text::read(text, |whole| {
        if secret_view == text {
            test_whole(whole, None);
        } else {
            Text::read(&secret_view, |masked| test_whole(whole, Some(masked)));
        }
    });
}
