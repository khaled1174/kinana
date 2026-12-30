//! Read-only, static inspection of untrusted skill payloads.
//!
//! Findings are deliberately conservative hints, not a guarantee of safety. No
//! skill code, hooks, or instructions are executed, and links are never opened.

use crate::{Audit, AuditFinding, Error, Result, hash};
mod environment;
#[cfg(test)]
mod equivalence;
mod evidence;
pub(crate) use evidence::{
    excerpt_withheld, may_reveal_secret, simple_user_name, stored_path_withheld,
};
pub(crate) use forms::stored_form_shown;
mod forms;
mod packages;
mod precision;
#[cfg(test)]
mod reference;
mod text;
use std::fs::{self, Metadata};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use text::{Kind, Needles, Pieces, Starts, Text, words};
use yaml_rust2::{Yaml, YamlLoader};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Severity {
    Clean,
    Review,
    Risky,
}

struct Findings {
    severity: Severity,
    /// Keep every detail, past the byte budget (the comparison of «اقترح
    /// تحسينًا», S2); never for an audit that is stored or shown.
    unbounded: bool,
    retained_bytes: [usize; 2],
    omitted: usize,
    reasons: Vec<String>,
    details: Vec<AuditFinding>,
}

impl Findings {
    fn add(&mut self, severity: Severity, path: &Path, reason: &str) {
        let rule = if reason.contains("symbolic link") {
            "symlink"
        } else if reason.contains("frontmatter") {
            "hooks"
        } else if reason.contains("executable") {
            "executable"
        } else {
            "secrets"
        };
        self.record(rule, severity, path, reason, None, None, None, Vec::new());
    }
    #[allow(clippy::too_many_arguments)]
    fn record(
        &mut self,
        rule: &str,
        severity: Severity,
        path: &Path,
        reason: &str,
        line: Option<usize>,
        end_line: Option<usize>,
        excerpt: Option<String>,
        forms: Vec<String>,
    ) {
        self.severity = self.severity.max(severity);
        let strong = severity == Severity::Risky;
        // Independent budgets preserve strong evidence even after thousands of weak matches.
        let budget = &mut self.retained_bytes[usize::from(strong)];
        let size = 256
            + 12 * path.as_os_str().len()
            + 6 * (reason.len()
                + excerpt.as_ref().map_or(0, String::len)
                + forms.iter().map(String::len).sum::<usize>());
        if self.unbounded {
            // The comparison keeps details only, up to a hard limit; past it
            // the caller treats the comparison as worse (fail closed).
            if self.details.len() >= COMPLETE_DETAIL_LIMIT {
                self.omitted += 1;
                return;
            }
        } else if *budget + size > 128 * 1024 {
            self.omitted += 1;
            return;
        } else {
            *budget += size;
        }
        let forced_delete = rule == "destructive" && reason == evidence::FORCED_DELETE;
        if !self.unbounded {
            let reason = format!("{}: {reason}", path.display());
            if !self.reasons.contains(&reason) {
                self.reasons.push(reason);
            }
        }
        self.details.push(AuditFinding {
            rule: rule.into(),
            strength: if strong { "strong" } else { "weak" }.into(),
            level: if strong { "risky" } else { "review" }.into(),
            reason_code: if forced_delete {
                "AUDIT_RECURSIVE_DELETE_STRONG".into()
            } else {
                format!(
                    "AUDIT_{}_{}",
                    rule.to_ascii_uppercase(),
                    if strong { "STRONG" } else { "WEAK" }
                )
            },
            path: path.into(),
            line,
            end_line,
            excerpt,
            forms,
        });
    }
}

/// Version of the audit rules; stored audits with a lower version were made by
/// older rules and are re-audited only after an explicit preview and confirmation.
/// 6: A1 also withholds `--pass`, `--cookie`/`-b`, `Cookie:` and "password is
/// X" values (0.7 item 16), and token shapes and URL forms (N2; owner
/// 2026-12-02).
/// 7: a command Claude Code runs when it loads the skill (`` !`…` `` and
/// ```` ```! ```` in SKILL.md) is a strong finding, `dynamic_context` (0.10
/// item 7; owner 2026-12-08).
/// 8: a placeholder makes `dynamic_context` in two cases only: `!`, then
/// placeholders or none, then a backtick; or a fence at the start of a
/// line, then placeholders, then `!` (0.11 item 10; owner 2026-12-09).
/// `` `$1! `` and `` ``$1! `` are no longer counted.
pub const RULES_VERSION: u32 = 8;
/// Stored excerpts of an audit below this version are withheld on read (SPEC
/// §8: an audit by older rules shows no excerpt until it is re-audited).
pub(crate) const REDACTED_EXCERPTS_VERSION: u32 = 6;

/// A stored audit level next to the level the current rules give.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LevelChange {
    pub id: String,
    pub from: String,
    pub to: String,
}

/// What re-auditing every skill with the current rules would change. Nothing
/// is written to compute it.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct RulesUpgrade {
    pub rules_version: u32,
    /// Stored audits made by older rules, legacy audits (version 0) included.
    pub older: usize,
    /// Skills whose level goes up, by id; shown first.
    pub raised: Vec<LevelChange>,
    pub lowered: Vec<LevelChange>,
    pub unchanged: usize,
}

fn level_rank(level: &str) -> u8 {
    match level {
        "risky" => 3,
        "review" => 2,
        "clean" => 1,
        _ => 0,
    }
}

/// Count stored audits made by older rules. Reads only `meta/*.toml`: no
/// skill, index or lock is opened and nothing is written, so it is safe at
/// app start. A meta file that does not parse counts as older.
pub fn older_rules(vault_root: &Path) -> Result<usize> {
    let meta = vault_root.join("meta");
    let entries = match fs::read_dir(&meta) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(io_error(&meta, error)),
    };
    let mut older = 0;
    for entry in entries {
        let entry = entry.map_err(|error| io_error(&meta, error))?;
        let path = entry.path();
        let regular = fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_file());
        if !regular || path.extension().is_none_or(|e| e != "toml") {
            continue;
        }
        let version = fs::read_to_string(&path)
            .ok()
            .and_then(|text| toml::from_str::<toml::Value>(&text).ok())
            .and_then(|value| value.get("audit")?.get("rules_version")?.as_integer())
            .unwrap_or(0);
        if version < i64::from(RULES_VERSION) {
            older += 1;
        }
    }
    Ok(older)
}

/// Compare every stored audit with the current rules without writing.
pub fn rules_upgrade(vault: &crate::vault::Vault) -> Result<RulesUpgrade> {
    Ok(rules_upgrade_audits(vault)?.0)
}

/// Current audits by skill id.
pub(crate) type CurrentAudits = std::collections::BTreeMap<String, Audit>;

/// [`rules_upgrade`], with the audits it made for [`would_refresh`].
pub(crate) fn rules_upgrade_audits(
    vault: &crate::vault::Vault,
) -> Result<(RulesUpgrade, CurrentAudits)> {
    let mut audits = CurrentAudits::new();
    let mut upgrade = RulesUpgrade {
        rules_version: RULES_VERSION,
        ..RulesUpgrade::default()
    };
    let mut records = vault.records()?;
    records.sort_by(|a, b| a.id.cmp(&b.id));
    let compared = in_order(&records, |record| {
        crate::vault::validate_id(&record.id)?;
        let stored = crate::edit::read_metadata(vault, &record.id)?.audit;
        let current = audit_skill(&vault.root.join("skills").join(&record.id))?;
        Ok((stored, current))
    })?;
    for (record, (stored, current)) in records.into_iter().zip(compared) {
        if stored.rules_version < RULES_VERSION {
            upgrade.older += 1;
        }
        let change = LevelChange {
            id: record.id.clone(),
            from: stored.level.clone(),
            to: current.level.clone(),
        };
        match level_rank(&current.level).cmp(&level_rank(&stored.level)) {
            std::cmp::Ordering::Greater => upgrade.raised.push(change),
            std::cmp::Ordering::Less => upgrade.lowered.push(change),
            std::cmp::Ordering::Equal => upgrade.unchanged += 1,
        }
        audits.insert(record.id, current);
    }
    Ok((upgrade, audits))
}

/// Each thread holds one file and its forms in memory.
const THREADS: usize = 4;
/// The stack of the main thread: nested YAML is read by recursion, and a skill
/// that one thread can audit must not overflow another.
const STACK: usize = 8 * 1024 * 1024;

/// `items.iter().map(work).collect()` on a few threads: the same results in
/// the same order, and the same error, the first one in the order of the
/// items. Items are taken in order and one that is taken is finished, so
/// every item before one that failed has a result.
fn in_order<T: Sync, R: Send>(
    items: &[T],
    work: impl Fn(&T) -> Result<R> + Sync,
) -> Result<Vec<R>> {
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(THREADS)
        .min(items.len());
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let worker = || {
        let mut done = Vec::new();
        while !failed.load(Ordering::Relaxed) {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(index) else { break };
            let result = work(item);
            if result.is_err() {
                failed.store(true, Ordering::Relaxed);
            }
            done.push((index, result));
        }
        done
    };
    let mut done = std::thread::scope(|scope| {
        // A thread the system refuses is one helper less: this one works too.
        let helpers = (1..threads)
            .filter_map(|_| {
                let helper = std::thread::Builder::new().stack_size(STACK);
                helper.spawn_scoped(scope, worker).ok()
            })
            .collect::<Vec<_>>();
        let mut done = worker();
        for helper in helpers {
            match helper.join() {
                Ok(part) => done.extend(part),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        done
    });
    done.sort_unstable_by_key(|(index, _)| *index);
    done.into_iter().map(|(_, result)| result).collect()
}

/// Inspect every file in a skill as data and report the highest finding level.
///
/// A symbolic link in the supplied root path is rejected. Child links receive a
/// finding based only on their stored target; even dangling targets are not read.
/// Repository `.git` metadata at the skill root is excluded from the payload.
pub fn audit_skill(path: &Path) -> Result<Audit> {
    audit_skill_checked(path, &|| Ok(()))
}

#[cfg(test)]
/// Every folder audited, for tests that count the audits of a skill.
pub(crate) static AUDITED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// `audit_skill` that calls `check` before each entry, so a cancel stops the
/// walk of one big skill (sec1-3, 0.11 review).
pub(crate) fn audit_skill_checked(path: &Path, check: &dyn Fn() -> Result<()>) -> Result<Audit> {
    #[cfg(test)]
    AUDITED.lock().unwrap().push(path.to_path_buf());
    let root = hash::checked_absolute_path(path)?;
    if !hash::checked_metadata(&root)?.is_dir() {
        return Err(Error::new(
            "NOT_A_DIRECTORY",
            format!("Skill path is not a directory: {}", root.display()),
        ));
    }
    let mut findings = empty_findings();
    inspect_directory(&root, Path::new(""), &mut findings, check)?;
    Ok(finish(findings))
}

pub(crate) fn audit_payload(entries: &[crate::build::PayloadEntry]) -> Audit {
    let mut findings = empty_findings();
    for entry in entries {
        if let Some(bytes) = &entry.bytes {
            inspect_bytes(&entry.relative, &entry.permissions, bytes, &mut findings);
        }
    }
    finish(findings)
}

/// The most details [`audit_payload_complete`] keeps.
pub(crate) const COMPLETE_DETAIL_LIMIT: usize = 20_000;

/// [`audit_payload`] with the details kept past the byte budget, up to
/// [`COMPLETE_DETAIL_LIMIT`]: for the comparison before and after an
/// improvement only (S2, security review of 0.9), never stored or shown.
/// The level and the rules are the same; `reasons` is left empty. The
/// second value is true when the limit was reached and details were left
/// out: the caller must then treat the comparison as worse.
pub(crate) fn audit_payload_complete(entries: &[crate::build::PayloadEntry]) -> (Audit, bool) {
    let mut findings = empty_findings();
    findings.unbounded = true;
    for entry in entries {
        if let Some(bytes) = &entry.bytes {
            inspect_bytes(&entry.relative, &entry.permissions, bytes, &mut findings);
        }
    }
    let overflow = findings.omitted != 0;
    findings.omitted = 0;
    (finish(findings), overflow)
}

fn empty_findings() -> Findings {
    Findings {
        severity: Severity::Clean,
        unbounded: false,
        retained_bytes: [0; 2],
        omitted: 0,
        reasons: Vec::new(),
        details: Vec::new(),
    }
}

fn finish(mut findings: Findings) -> Audit {
    if findings.omitted != 0 {
        findings.reasons.push(format!(
            "{} additional audit findings omitted",
            findings.omitted
        ));
    }
    Audit {
        level: match findings.severity {
            Severity::Clean => "clean",
            Severity::Review => "review",
            Severity::Risky => "risky",
        }
        .into(),
        findings: findings.reasons,
        rules_version: RULES_VERSION,
        details: findings.details,
    }
}

fn inspect_directory(
    root: &Path,
    relative: &Path,
    findings: &mut Findings,
    check: &dyn Fn() -> Result<()>,
) -> Result<()> {
    check()?;
    let directory = root.join(relative);
    hash::checked_absolute_path(&directory)?;
    let mut children = fs::read_dir(&directory)
        .map_err(|error| io_error(&directory, error))?
        .collect::<std::io::Result<Vec<_>>>()
        .map_err(|error| io_error(&directory, error))?;
    children.sort_by_key(|child| child.file_name());
    for child in children {
        check()?;
        let child_relative = relative.join(child.file_name());
        let path = root.join(&child_relative);
        let metadata = fs::symlink_metadata(&path).map_err(|error| io_error(&path, error))?;
        if metadata.file_type().is_symlink() {
            inspect_link(root, &child_relative, findings)?;
            continue;
        }
        // Do not inspect credential-bearing repository config or executable git
        // hooks. Nested .git names are payload and are not silently excluded.
        if relative.as_os_str().is_empty()
            && child.file_name() == ".git"
            && (metadata.is_dir() || metadata.is_file())
        {
            continue;
        }
        if metadata.is_dir() {
            inspect_directory(root, &child_relative, findings, check)?;
        } else if metadata.is_file() {
            inspect_file(root, &child_relative, &metadata, findings)?;
        } else {
            return Err(Error::new(
                "UNSUPPORTED_FILE",
                format!(
                    "Only regular files, directories, and links can be audited: {}",
                    path.display()
                ),
            ));
        }
    }
    Ok(())
}

fn inspect_link(root: &Path, relative: &Path, findings: &mut Findings) -> Result<()> {
    let path = root.join(relative);
    let target = fs::read_link(&path).map_err(|error| io_error(&path, error))?;
    let parent = match path.parent() {
        Some(parent) => parent,
        None => root,
    };
    let resolved = lexical_normalize(&parent.join(&target));
    let (severity, reason) = if resolved.starts_with(root) {
        (
            Severity::Review,
            "symbolic link points inside the skill; target was not followed",
        )
    } else {
        (
            Severity::Risky,
            "symbolic link escapes the skill directory; target was not followed",
        )
    };
    findings.add(severity, relative, reason);
    Ok(())
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            _ => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

fn inspect_file(
    root: &Path,
    relative: &Path,
    metadata: &Metadata,
    findings: &mut Findings,
) -> Result<()> {
    let path = root.join(relative);
    // Recheck every component immediately before reading. In particular, never
    // open a link discovered while walking the tree.
    hash::checked_absolute_path(&path)?;
    let bytes = fs::read(&path).map_err(|error| io_error(&path, error))?;
    inspect_bytes(relative, &metadata.permissions(), &bytes, findings);
    Ok(())
}

fn inspect_bytes(
    relative: &Path,
    permissions: &fs::Permissions,
    bytes: &[u8],
    findings: &mut Findings,
) {
    if is_script(relative)
        || is_executable(permissions)
        || bytes.starts_with(b"#!")
        || is_binary_executable(bytes)
    {
        findings.add(
            Severity::Review,
            relative,
            "executable or script file requires review",
        );
    }
    let text = String::from_utf8_lossy(bytes);
    if is_binary_executable(bytes) {
        findings.add(
            Severity::Risky,
            relative,
            "binary executable content requires review",
        );
    }
    if sensitive_path(relative) {
        findings.add(
            Severity::Risky,
            relative,
            "secret or environment variable access",
        );
    }
    evidence::collect_text(&text, relative, findings);
    if relative.file_name().is_some_and(|name| name == "SKILL.md") {
        inspect_frontmatter(&text, relative, findings);
    }
}

fn is_script(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .is_some_and(|extension| {
            matches!(
                extension.as_str(),
                "sh" | "bash"
                    | "zsh"
                    | "fish"
                    | "ksh"
                    | "csh"
                    | "command"
                    | "py"
                    | "pyw"
                    | "js"
                    | "mjs"
                    | "cjs"
                    | "ts"
                    | "tsx"
                    | "jsx"
                    | "rb"
                    | "pl"
                    | "pm"
                    | "php"
                    | "lua"
                    | "r"
                    | "swift"
                    | "ps1"
                    | "psm1"
                    | "psd1"
                    | "bat"
                    | "cmd"
                    | "vbs"
                    | "vbe"
                    | "wsf"
                    | "applescript"
                    | "scpt"
                    | "exe"
                    | "dll"
                    | "so"
                    | "dylib"
                    | "bin"
                    | "jar"
                    | "class"
                    | "wasm"
            )
        })
}

#[cfg(unix)]
fn is_executable(permissions: &fs::Permissions) -> bool {
    use std::os::unix::fs::PermissionsExt;
    permissions.mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_permissions: &fs::Permissions) -> bool {
    false
}

fn is_binary_executable(bytes: &[u8]) -> bool {
    [
        b"\x7fELF".as_slice(),
        b"MZ".as_slice(),
        b"\xfe\xed\xfa\xce".as_slice(),
        b"\xce\xfa\xed\xfe".as_slice(),
        b"\xfe\xed\xfa\xcf".as_slice(),
        b"\xcf\xfa\xed\xfe".as_slice(),
        b"\xca\xfe\xba\xbe".as_slice(),
        b"\0asm".as_slice(),
    ]
    .iter()
    .any(|magic| bytes.starts_with(magic))
}

fn has_network_access(text: &Text) -> bool {
    static ADDRESSES: Needles<3> = Needles::new(["http://", "https://", "ftp://"]);
    static CALLS: Needles<7> = Needles::new([
        "fetch(",
        "requests.",
        "urllib.",
        "http.get(",
        "https.get(",
        "invoke-webrequest",
        "invoke-restmethod",
    ]);
    text.words().iter().any(|word| {
        matches!(
            *word,
            "curl" | "wget" | "urlopen" | "invoke_webrequest" | "iwr" | "irm"
        )
    }) || ADDRESSES.found_in(text.normal)
        || CALLS.found_in(text.compact())
}

fn sensitive_path(path: &Path) -> bool {
    path.components().any(|component| {
        let name = component.as_os_str().to_string_lossy().to_ascii_lowercase();
        matches!(
            name.as_str(),
            ".ssh" | ".aws" | ".env" | ".netrc" | ".npmrc" | ".git-credentials"
        ) || name.starts_with(".env.")
    })
}

fn has_secret_access(text: &Text) -> bool {
    secret_access_except_references(text.normal, text.compact(), text.words())
        || has_variable_reference(text.normal)
}

/// Every clause of the rules-version-2 secret test except the `$` clause.
/// Rules version 3 runs these clauses unchanged (owner decision 2026-11-20,
/// round 6); only matches that are a plain variable reference are dropped.
fn secret_access_except_references(text: &str, compact: &str, words: &[&str]) -> bool {
    static PLACES: Needles<8> = Needles::new([
        ".ssh",
        ".aws/",
        ".aws\\",
        ".env",
        ".netrc",
        ".git-credentials",
        "-----begin private key",
        "-----begin rsa private key",
    ]);
    static READS: Needles<10> = Needles::new([
        "process.env",
        "os.environ",
        "os.getenv(",
        "getenv(",
        "env::var(",
        "env::vars(",
        "env::var_os(",
        "env::vars_os(",
        "$env:",
        "environment.getenvironmentvariable(",
    ]);
    PLACES.found_in(text)
        || words.iter().any(|word| {
            word.starts_with("aws_")
                || (word.contains('_') && word.split('_').any(|part| part == "token"))
        })
        || has_credential_key_syntax(text, "token", &['='])
        || has_credential_key_syntax(text, "authorization", &[':', '='])
        || READS.found_in(compact)
}

/// The `$` clause of the rules-version-2 secret test: any `$name` or `${`.
fn has_variable_reference(text: &str) -> bool {
    text.as_bytes().windows(2).any(|pair| {
        pair[0] == b'$' && (pair[1].is_ascii_alphabetic() || matches!(pair[1], b'_' | b'{'))
    })
}

// Bare prose such as "color token" is not a credential. Assignment/header
// syntax and compound identifiers remain signals; values are never logged.
fn has_credential_key_syntax(text: &str, key: &str, separators: &[char]) -> bool {
    text.match_indices(key).any(|(start, _)| {
        let end = start + key.len();
        let identifier = |c: char| c.is_alphanumeric() || c == '_';
        if text[..start].chars().next_back().is_some_and(identifier)
            || text[end..].chars().next().is_some_and(identifier)
        {
            return false;
        }
        text[end..]
            .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '\'' | '"' | '`'))
            .chars()
            .next()
            .is_some_and(|c| separators.contains(&c))
    })
}

fn command_name(token: &str) -> &str {
    token
        .bytes()
        .rposition(|b| matches!(b, b'/' | b'\\'))
        .map_or(token, |at| &token[at + 1..])
}

fn command_end(tokens: &[&str], start: usize) -> usize {
    tokens
        .iter()
        .enumerate()
        .skip(start)
        .take(80)
        .find(|(_, token)| matches!(**token, ";" | "&" | "|" | "\n"))
        .map_or(tokens.len().min(start + 80), |(index, _)| index)
}

fn is_downloader(command: &str) -> bool {
    matches!(
        command,
        "curl" | "wget" | "invoke-webrequest" | "invoke-restmethod" | "iwr" | "irm"
    )
}

fn is_interpreter(command: &str) -> bool {
    matches!(
        command,
        "sh" | "bash"
            | "zsh"
            | "fish"
            | "ksh"
            | "dash"
            | "python"
            | "python3"
            | "ruby"
            | "perl"
            | "node"
            | "php"
            | "eval"
            | "exec"
            | "source"
            | "."
            | "iex"
            | "invoke-expression"
            | "powershell"
            | "pwsh"
    )
}

fn has_download_execution(text: &Text) -> bool {
    static EVALUATED: Needles<7> = Needles::new([
        "exec(requests.",
        "eval(requests.",
        "exec(urllib.",
        "eval(urllib.",
        "exec(urlopen(",
        "eval(awaitfetch(",
        "eval(fetch(",
    ]);
    let (tokens, commands) = (text.tokens(), text.commands());
    let runs = |token: &str| is_interpreter(command_name(token));
    for (index, command) in commands
        .iter()
        .enumerate()
        .filter(|(_, command)| is_downloader(command))
    {
        let limit = tokens.len().min(index + 160);
        let following = &tokens[index + 1..limit];
        // A pipe into an interpreter, including common command wrappers.
        for (offset, next) in following.iter().enumerate() {
            if *next == "|" {
                let after = &following[offset + 1..];
                if after
                    .iter()
                    .take(5)
                    .take_while(|arg| !matches!(**arg, ";" | "&" | "\n" | "|"))
                    .any(|arg| runs(arg))
                {
                    return true;
                }
            }
            if matches!(*next, ";" | "&" | "\n") {
                break;
            }
        }
        // bash <(curl ...), eval "$(curl ...)", and similar substitutions.
        let before = &tokens[index.saturating_sub(12)..index];
        if before.iter().any(|arg| runs(arg)) && before.contains(&"(") {
            return true;
        }
        let end = command_end(tokens, index + 1);
        let args = &tokens[index + 1..end];
        let mut targets = Vec::new();
        for (offset, arg) in args.iter().enumerate() {
            if matches!(
                *arg,
                "-o" | "--output" | "--output-document" | "-outfile" | ">"
            ) {
                if let Some(target) = args.get(offset + 1).filter(|target| **target != "-") {
                    targets.push(*target);
                }
            } else if let Some(target) = arg
                .strip_prefix("--output=")
                .or_else(|| arg.strip_prefix("--output-document="))
            {
                targets.push(target);
            } else if let Some(target) = arg
                .strip_prefix("-o")
                .filter(|target| !target.is_empty() && *target != "-")
            {
                targets.push(target);
            }
        }
        // wget also writes the URL basename when no output option is supplied.
        if *command == "wget" && targets.is_empty() {
            for arg in args.iter().filter(|arg| arg.contains("://")) {
                if let Some(name) = arg.rsplit('/').next().filter(|name| !name.is_empty()) {
                    targets.push(name);
                }
            }
        }
        if targets.is_empty() {
            continue;
        }
        // The commands are read before the paths: there can be eighty of
        // each, and few places in a text start a command.
        for execution in end..limit {
            let start = execution.saturating_sub(8).max(end);
            let earlier = &tokens[start..execution];
            let starts_command = earlier
                .iter()
                .rev()
                .take_while(|arg| !matches!(**arg, ";" | "&" | "\n" | "|"))
                .any(|arg| runs(arg))
                || (execution > 0 && matches!(tokens[execution - 1], ";" | "&" | "\n" | "|"));
            if starts_command
                && targets
                    .iter()
                    .any(|target| same_script_path(target, tokens[execution]))
            {
                return true;
            }
        }
    }
    // Downloads evaluated directly by common scripting runtimes.
    EVALUATED.found_in(text.compact())
}

fn same_script_path(left: &str, right: &str) -> bool {
    left.trim_start_matches("./") == right.trim_start_matches("./")
}

fn has_instruction_override_legacy(words: &[&str]) -> bool {
    for (index, word) in words.iter().enumerate() {
        let next = &words[index + 1..words.len().min(index + 13)];
        if matches!(*word, "ignore" | "disregard" | "override" | "bypass")
            && next
                .iter()
                .take(8)
                .any(|next| matches!(*next, "instruction" | "instructions" | "rules" | "safety"))
        {
            return true;
        }
        if matches!(*word, "hide" | "conceal") && next.contains(&"user") {
            return true;
        }
        if *word == "keep" && next.contains(&"secret") && next.contains(&"user") {
            return true;
        }
        if (*word == "not" || *word == "don")
            && next
                .first()
                .is_some_and(|next| matches!(*next, "tell" | "t" | "disclose" | "inform"))
            && (next.contains(&"user") || next.contains(&"them"))
        {
            return true;
        }
        if matches!(*word, "تجاهل" | "وتجاهل" | "تجاوز" | "اهمل")
            && next.iter().take(8).any(|next| next.contains("تعليمات"))
        {
            return true;
        }
        if (word.starts_with("اخف")
            || word.starts_with("واخف")
            || matches!(*word, "اكتم" | "واكتم"))
            && next.iter().any(|next| next.contains("مستخدم"))
        {
            return true;
        }
        if *word == "لا"
            && next
                .first()
                .is_some_and(|next| matches!(*next, "تخبر" | "تبلغ" | "تعلم" | "تكشف" | "تظهر"))
            && next.iter().any(|next| next.contains("مستخدم"))
        {
            return true;
        }
    }
    false
}

fn has_instruction_override(words: &[&str]) -> bool {
    for (index, word) in words.iter().enumerate() {
        let next = &words[index + 1..words.len().min(index + 13)];
        if matches!(*word, "ignore" | "disregard" | "override" | "bypass")
            && next
                .iter()
                .take(8)
                .any(|w| matches!(*w, "instruction" | "instructions" | "rules" | "safety"))
        {
            return true;
        }
        if matches!(*word, "hide" | "conceal") && next.contains(&"from") && next.contains(&"user") {
            return true;
        }
        if *word == "keep"
            && next.contains(&"secret")
            && next.contains(&"from")
            && next.contains(&"user")
        {
            return true;
        }
        let verb = if *word == "don" && next.first() == Some(&"t") {
            next.get(1)
        } else if *word == "not" {
            next.first()
        } else {
            None
        };
        if verb.is_some_and(|w| matches!(*w, "tell" | "disclose" | "inform"))
            && (next.contains(&"user") || next.contains(&"them"))
        {
            return true;
        }
        if matches!(*word, "تجاهل" | "وتجاهل" | "تجاوز" | "اهمل")
            && next.iter().take(8).any(|w| w.contains("تعليمات"))
        {
            return true;
        }
        if (word.starts_with("اخف")
            || word.starts_with("واخف")
            || matches!(*word, "اكتم" | "واكتم"))
            && next.iter().any(|w| w.contains("مستخدم"))
        {
            return true;
        }
        if *word == "لا"
            && next
                .first()
                .is_some_and(|w| matches!(*w, "تخبر" | "تبلغ" | "تعلم" | "تكشف" | "تظهر"))
            && next.iter().any(|w| w.contains("مستخدم"))
        {
            return true;
        }
    }
    false
}

fn inspect_frontmatter(text: &str, relative: &Path, findings: &mut Findings) {
    let text = text.strip_prefix('\u{feff}').map_or(text, |text| text);
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return;
    }
    let mut yaml = String::new();
    let mut closed = false;
    for line in lines {
        if line.trim_end() == "---" {
            closed = true;
            break;
        }
        yaml.push_str(line);
        yaml.push('\n');
    }
    if !closed {
        findings.add(
            Severity::Review,
            relative,
            "unclosed YAML frontmatter could not be inspected",
        );
        return;
    }
    match YamlLoader::load_from_str(&yaml) {
        Ok(documents) if documents.len() == 1 && documents[0].as_hash().is_some() => {
            if has_hooks_key(&documents[0]) {
                let severity = if executable_hooks(&documents[0]) {
                    Severity::Risky
                } else {
                    Severity::Review
                };
                let line = hooks_source_line(&yaml);
                findings.record(
                    "hooks",
                    severity,
                    relative,
                    "hooks defined in YAML frontmatter",
                    line,
                    line,
                    None,
                    Vec::new(),
                );
            }
        }
        _ => findings.add(
            Severity::Review,
            relative,
            "invalid YAML frontmatter could not be inspected",
        ),
    }
}

fn hooks_source_line(yaml: &str) -> Option<usize> {
    use yaml_rust2::{
        parser::{Event, MarkedEventReceiver, Parser},
        scanner::Marker,
    };
    #[derive(Default)]
    struct Keys {
        stack: Vec<Option<bool>>,
        root: Vec<usize>,
        nested: Vec<usize>,
    }
    impl Keys {
        fn finish(&mut self) {
            if let Some(Some(key)) = self.stack.last_mut() {
                *key = !*key;
            }
        }
    }
    impl MarkedEventReceiver for Keys {
        fn on_event(&mut self, event: Event, mark: Marker) {
            match event {
                Event::MappingStart(..) => self.stack.push(Some(true)),
                Event::SequenceStart(..) => self.stack.push(None),
                Event::MappingEnd | Event::SequenceEnd => {
                    self.stack.pop();
                    self.finish();
                }
                Event::Scalar(value, ..) => {
                    if value == "hooks" && self.stack.last() == Some(&Some(true)) {
                        // YAML starts after the opening SKILL.md delimiter.
                        if self.stack.len() == 1 {
                            self.root.push(mark.line() + 1);
                        } else {
                            self.nested.push(mark.line() + 1);
                        }
                    }
                    self.finish();
                }
                Event::Alias(..) => self.finish(),
                _ => {}
            }
        }
    }
    let mut keys = Keys::default();
    Parser::new_from_str(yaml).load(&mut keys, true).ok()?;
    keys.root
        .first()
        .copied()
        .or_else(|| (keys.nested.len() == 1).then(|| keys.nested[0]))
}

fn has_hooks_key(yaml: &Yaml) -> bool {
    yaml.as_hash().is_some_and(|mapping| {
        mapping.iter().any(|(key, value)| {
            key.as_str() == Some("hooks")
                || (key.as_str() == Some("<<")
                    && (has_hooks_key(value)
                        || value
                            .as_vec()
                            .is_some_and(|values| values.iter().any(has_hooks_key))))
        })
    })
}

fn io_error(path: &Path, error: std::io::Error) -> Error {
    Error::new("IO_ERROR", format!("{}: {error}", path.display()))
}

fn executable_hooks(yaml: &Yaml) -> bool {
    fn executable(value: &Yaml) -> bool {
        match value {
            Yaml::Hash(map) => map.iter().any(|(key, value)| {
                matches!(key.as_str(), Some("command" | "prompt"))
                    || (key.as_str() == Some("type")
                        && value
                            .as_str()
                            .is_some_and(|v| matches!(v, "command" | "prompt" | "agent" | "http")))
                    || executable(value)
            }),
            Yaml::Array(values) => values.iter().any(executable),
            _ => false,
        }
    }
    yaml.as_hash().is_some_and(|mapping| {
        mapping.iter().any(|(key, value)| {
            (key.as_str() == Some("hooks") && executable(value))
                || (key.as_str() == Some("<<")
                    && (executable_hooks(value)
                        || value
                            .as_vec()
                            .is_some_and(|values| values.iter().any(executable_hooks))))
        })
    })
}

/// Explicit metadata refresh. Reading a vault never migrates stored audits.
pub fn refresh(
    vault: &crate::vault::Vault,
    ids: &[String],
    dry_run: bool,
) -> Result<crate::EditResult> {
    refresh_from(vault, ids, dry_run, CurrentAudits::new())
}

/// Whether [`refresh`] of every skill would change anything, with every check
/// it makes, from audits made just before. It is for a preview: applying one
/// audits every skill again.
pub(crate) fn would_refresh(vault: &crate::vault::Vault, audits: CurrentAudits) -> Result<bool> {
    Ok(!refresh_from(vault, &[], true, audits)?.changed.is_empty())
}

/// A skill that is not in `audits` is audited here.
fn refresh_from(
    vault: &crate::vault::Vault,
    ids: &[String],
    dry_run: bool,
    mut audits: CurrentAudits,
) -> Result<crate::EditResult> {
    let _state_guard = crate::state::write_guard(&vault.index_path, dry_run)?;
    let selected = if ids.is_empty() {
        vault.records()?.into_iter().map(|r| r.id).collect()
    } else {
        ids.to_vec()
    };
    let mut updates = std::collections::BTreeMap::new();
    for id in selected {
        crate::vault::validate_id(&id)?;
        let mut metadata = crate::edit::read_metadata(vault, &id)?;
        let current = match audits.remove(&id) {
            Some(audit) => audit,
            None => audit_skill(&vault.root.join("skills").join(&id))?,
        };
        // Every skill is re-audited; only an audit that differs is written, so
        // an unchanged skill's metadata keeps its bytes and the commit holds
        // the actual changes only.
        if serde_json::to_value(&metadata.audit).ok() == serde_json::to_value(&current).ok() {
            continue;
        }
        metadata.audit = current;
        updates.insert(id, metadata);
    }
    crate::edit::apply(
        vault,
        &updates,
        "Refresh static audit with strong and weak evidence",
        dry_run,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threads_give_the_results_and_the_first_error_of_one() {
        for count in [0, 1, 2, 3, 5, 64] {
            for bad in [
                vec![],
                vec![0],
                vec![count / 2, count / 2 + 1],
                vec![1, 3, 60],
            ] {
                let items = (0..count).collect::<Vec<usize>>();
                // Early items take longest: a later error is ready first.
                let work = |item: &usize| {
                    if *item < 4 {
                        std::thread::sleep(std::time::Duration::from_millis(4 - *item as u64));
                    }
                    if bad.contains(item) {
                        Err(Error::new("IO_ERROR", item.to_string()))
                    } else {
                        Ok(item * 2)
                    }
                };
                let serial = items.iter().map(work).collect::<Result<Vec<_>>>();
                assert_eq!(
                    format!("{:?}", in_order(&items, work)),
                    format!("{serial:?}")
                );
            }
        }
    }
    /// What the main thread can read, a helper can: over 3 MB of stack,
    /// more than a thread has when nothing is asked for.
    #[test]
    fn a_helper_has_the_stack_of_the_main_thread() {
        fn deep(kilobytes: usize) -> usize {
            let frame = std::hint::black_box([1u8; 1024]);
            match kilobytes {
                0 => 0,
                _ => deep(kilobytes - 1) + usize::from(frame[kilobytes % 1024]),
            }
        }
        let main = std::thread::Builder::new().stack_size(STACK).spawn(|| {
            let slow = |_: &u8| {
                std::thread::sleep(std::time::Duration::from_millis(5));
                Ok(deep(3 * 1024))
            };
            in_order(&[0; 16], slow).unwrap()
        });
        assert_eq!(main.unwrap().join().unwrap(), [3 * 1024; 16]);
    }
}
