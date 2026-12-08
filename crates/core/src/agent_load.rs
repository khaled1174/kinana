//! C18: will each agent load this skill? (0.6, `docs/0.6-spec-proposal.md` §3)
//!
//! One responsibility: the load rules. The check is deterministic and never
//! writes. It reads only the frontmatter of `SKILL.md`, its line count, and
//! the list of entries inside the skill directory. It does not read outside
//! the skill directory and does not follow a symbolic link (L3). The result
//! is a hint: it does not change `audit.level` and does not gate activation
//! (L2); nothing in the audit or activation code calls it.
//!
//! Every rule comes from the official documentation of Kinana's three agents
//! or from the Agent Skills specification, quoted word for word below with
//! the date each was read (one date per rule since 0.9). CL-3 and CX-1 (project budget) are deferred by the
//! owner's decision 14أ and are not implemented.

use crate::{Error, Result, hash};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use yaml_rust2::Yaml;

/// The agent a result row is about. `any` holds the Agent Skills
/// specification and style rules, which are not about one agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadAgent {
    Claude,
    Codex,
    Cursor,
    Any,
}

/// A finding's effect, and a row's status (the same values in the contract).
/// The four load labels, mildest first, then `hint` for specification,
/// style and advice findings, which never change a row's load status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Loads,
    LoadsWithCaveat,
    ContradictsDocs,
    DoesNotLoad,
    Hint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    /// An agent's official documentation.
    Docs,
    /// The Agent Skills specification (agentskills.io).
    Spec,
    /// Kinana's own style suggestions: no official source.
    Style,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Rule {
    #[serde(rename = "CL-1")]
    Cl1,
    #[serde(rename = "CL-2")]
    Cl2,
    #[serde(rename = "CL-4")]
    Cl4,
    #[serde(rename = "CX-2")]
    Cx2,
    #[serde(rename = "CX-3")]
    Cx3,
    #[serde(rename = "CU-1")]
    Cu1,
    #[serde(rename = "CU-2")]
    Cu2,
    #[serde(rename = "CU-3")]
    Cu3,
    #[serde(rename = "AS-1")]
    As1,
    #[serde(rename = "AS-2")]
    As2,
    #[serde(rename = "AS-3")]
    As3,
    #[serde(rename = "ST-1")]
    St1,
    #[serde(rename = "ST-2")]
    St2,
    #[serde(rename = "ST-3")]
    St3,
    #[serde(rename = "ST-4")]
    St4,
}

impl Rule {
    pub const ALL: [Rule; 15] = [
        Rule::Cl1,
        Rule::Cl2,
        Rule::Cl4,
        Rule::Cx2,
        Rule::Cx3,
        Rule::Cu1,
        Rule::Cu2,
        Rule::Cu3,
        Rule::As1,
        Rule::As2,
        Rule::As3,
        Rule::St1,
        Rule::St2,
        Rule::St3,
        Rule::St4,
    ];

    /// The stable identifier, as in the contract (`CL-1`, `ST-2`, ...).
    pub fn id(self) -> &'static str {
        self.spec().id
    }

    /// The rule's text, word for word: the official text a `docs` or `spec`
    /// rule rests on, or Kinana's own wording of a `style` suggestion. Sent
    /// with the rule's id to «اقترح تحسينًا» (proposal §3.3).
    pub fn quote(self) -> &'static str {
        self.spec().quote
    }

    fn spec(self) -> &'static RuleSpec {
        RULES
            .iter()
            .find(|spec| spec.rule == self)
            .expect("every rule has a table row")
    }
}

/// One finding. `source` and `read_on` are present for the `docs` and `spec`
/// categories only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    pub rule: Rule,
    pub category: Category,
    pub effect: Effect,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_on: Option<String>,
}

/// The result for one agent: the `agent_load` entry of the JSON contract
/// (`docs/0.6-json-proposal.md` §2), serialized as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentLoad {
    pub agent: LoadAgent,
    pub status: Effect,
    pub findings: Vec<Finding>,
}

const CLAUDE_SOURCE: &str = "code.claude.com/docs/en/skills";
const CODEX_SOURCE: &str = "learn.chatgpt.com/docs/build-skills";
// cursor.com/docs/context/skills (the address in the proposal) redirects here.
const CURSOR_SOURCE: &str = "cursor.com/docs/skills";
const SPEC_SOURCE: &str = "agentskills.io/specification";
/// The date most quotes below were read again from the public page, without
/// signing in and without a model. The proposal's first reading was on
/// 2026-11-20; CL-2 and CL-4 were quoted word for word for the first time on
/// this date (0.6, question 3, answer أ).
const READ_2026_11_28: &str = "2026-11-28";
/// CL-2 and CL-4 were read again word for word on this date (0.9, SPEC
/// «C18»; evidence `docs/evidence/0.9/c18/claude-skills-2026-12-06.txt`).
const READ_2026_12_06: &str = "2026-12-06";

struct RuleSpec {
    rule: Rule,
    id: &'static str,
    agent: LoadAgent,
    category: Category,
    effect: Effect,
    source: Option<&'static str>,
    /// The date `quote` was read from `source` (each rule its own, SPEC 0.9
    /// «C18»). `None` for a style rule, which has no source.
    read_on: Option<&'static str>,
    /// The official text a `docs` or `spec` rule rests on, word for word;
    /// for a `style` rule, Kinana's own wording of the suggestion.
    quote: &'static str,
}

const RULES: &[RuleSpec] = &[
    RuleSpec {
        rule: Rule::Cl1,
        id: "CL-1",
        agent: LoadAgent::Claude,
        category: Category::Docs,
        effect: Effect::LoadsWithCaveat,
        source: Some(CLAUDE_SOURCE),
        read_on: Some(READ_2026_11_28),
        quote: "the combined `description` and `when_to_use` text is truncated at 1,536 characters in the skill listing to reduce context usage.",
    },
    RuleSpec {
        rule: Rule::Cl2,
        id: "CL-2",
        agent: LoadAgent::Claude,
        category: Category::Docs,
        effect: Effect::Hint,
        source: Some(CLAUDE_SOURCE),
        read_on: Some(READ_2026_12_06),
        quote: "Keep `SKILL.md` under 500 lines. Move detailed reference material to separate files.",
    },
    RuleSpec {
        rule: Rule::Cl4,
        id: "CL-4",
        agent: LoadAgent::Claude,
        category: Category::Docs,
        effect: Effect::Loads,
        source: Some(CLAUDE_SOURCE),
        read_on: Some(READ_2026_12_06),
        quote: "Set to `true` to prevent Claude from automatically loading this skill. Use for workflows you want to trigger manually with `/name`.",
    },
    RuleSpec {
        rule: Rule::Cx2,
        id: "CX-2",
        agent: LoadAgent::Codex,
        category: Category::Docs,
        effect: Effect::LoadsWithCaveat,
        source: Some(CODEX_SOURCE),
        read_on: Some(READ_2026_11_28),
        quote: "allow_implicit_invocation (default: true): When false, Codex won’t implicitly invoke the skill based on user prompt; explicit $skill invocation still works.",
    },
    RuleSpec {
        rule: Rule::Cx3,
        id: "CX-3",
        agent: LoadAgent::Codex,
        category: Category::Docs,
        effect: Effect::Loads,
        source: Some(CODEX_SOURCE),
        read_on: Some(READ_2026_11_28),
        quote: "Codex scans .agents/skills in every directory from your current working directory up to the repository root",
    },
    RuleSpec {
        rule: Rule::Cu1,
        id: "CU-1",
        agent: LoadAgent::Cursor,
        category: Category::Docs,
        effect: Effect::ContradictsDocs,
        source: Some(CURSOR_SOURCE),
        read_on: Some(READ_2026_11_28),
        quote: "Lowercase letters, numbers, and hyphens only. Must match the parent folder name.",
    },
    RuleSpec {
        rule: Rule::Cu2,
        id: "CU-2",
        agent: LoadAgent::Cursor,
        category: Category::Docs,
        effect: Effect::Loads,
        source: Some(CURSOR_SOURCE),
        read_on: Some(READ_2026_11_28),
        quote: "When `true`, the skill is only included when explicitly invoked via `/skill-name`",
    },
    RuleSpec {
        rule: Rule::Cu3,
        id: "CU-3",
        agent: LoadAgent::Cursor,
        category: Category::Docs,
        effect: Effect::Loads,
        source: Some(CURSOR_SOURCE),
        read_on: Some(READ_2026_11_28),
        quote: "For compatibility, Cursor also loads skills from Claude and Codex directories: `.claude/skills/`, `.codex/skills/`, `~/.claude/skills/`, and `~/.codex/skills/`",
    },
    RuleSpec {
        rule: Rule::As1,
        id: "AS-1",
        agent: LoadAgent::Any,
        category: Category::Spec,
        effect: Effect::Hint,
        source: Some(SPEC_SOURCE),
        read_on: Some(READ_2026_11_28),
        quote: "Must be 1-64 characters. May only contain unicode lowercase alphanumeric characters (`a-z`, `0-9`) and hyphens (`-`). Must not start or end with a hyphen (-). Must not contain consecutive hyphens (--). Must match the parent directory name.",
    },
    RuleSpec {
        rule: Rule::As2,
        id: "AS-2",
        agent: LoadAgent::Any,
        category: Category::Spec,
        effect: Effect::Hint,
        source: Some(SPEC_SOURCE),
        read_on: Some(READ_2026_11_28),
        quote: "Must be 1-1024 characters",
    },
    RuleSpec {
        rule: Rule::As3,
        id: "AS-3",
        agent: LoadAgent::Any,
        category: Category::Spec,
        effect: Effect::Hint,
        source: Some(SPEC_SOURCE),
        read_on: Some(READ_2026_11_28),
        quote: "Keep your main SKILL.md under 500 lines",
    },
    // Style suggestions (§2): Kinana's own, with no official source and no
    // effect on any load status. They read SKILL.md and the file list only,
    // and none depends on the language of the text (question 4, answer أ).
    RuleSpec {
        rule: Rule::St1,
        id: "ST-1",
        agent: LoadAgent::Any,
        category: Category::Style,
        effect: Effect::Hint,
        source: None,
        read_on: None,
        quote: "The description is shorter than 40 characters.",
    },
    RuleSpec {
        rule: Rule::St2,
        id: "ST-2",
        agent: LoadAgent::Any,
        category: Category::Style,
        effect: Effect::Hint,
        source: None,
        read_on: None,
        quote: "A relative link in SKILL.md names a file that is not inside the skill directory.",
    },
    RuleSpec {
        rule: Rule::St3,
        id: "ST-3",
        agent: LoadAgent::Any,
        category: Category::Style,
        effect: Effect::Hint,
        source: None,
        read_on: None,
        quote: "SKILL.md is longer than 500 lines and the skill has no supporting reference files.",
    },
    RuleSpec {
        rule: Rule::St4,
        id: "ST-4",
        agent: LoadAgent::Any,
        category: Category::Style,
        effect: Effect::Hint,
        source: None,
        read_on: None,
        quote: "evals.json is present and invalid.",
    },
];

/// Claude truncates the combined text above this many characters (CL-1).
const CLAUDE_LISTING_CHARS: usize = 1536;
/// Both Claude (CL-2) and the specification (AS-3) name this line count.
const SKILL_MD_LINES: usize = 500;
/// The specification's name length (AS-1).
const NAME_CHARS: usize = 64;
/// A description shorter than this gets a style suggestion (ST-1).
const SHORT_DESCRIPTION_CHARS: usize = 40;

/// What the rules look at, read once from inside the skill directory.
struct Facts {
    directory_name: Option<String>,
    name: String,
    description: String,
    when_to_use: Option<String>,
    disable_model_invocation: bool,
    lines: usize,
    /// Relative link targets in the body of SKILL.md (ST-2), as written.
    links: Vec<String>,
    /// Regular files inside the skill directory, relative to it.
    files: BTreeSet<PathBuf>,
    /// Directories inside the skill directory, relative to it.
    directories: BTreeSet<PathBuf>,
    /// Whether `evals.json` is present and invalid (ST-4).
    evals_invalid: bool,
}

/// The per-skill rules for `skill_dir` (the directory that holds `SKILL.md`).
///
/// Returns one entry for each agent with at least one finding, in the order
/// `claude`, `codex`, `cursor`, `any`. An empty list means no finding: the
/// skill loads for every agent as documented. A row's status is its most
/// severe load effect; `hint` findings never raise it, and the `any` row's
/// status is `hint`.
///
/// Errors: `SYMLINK_REJECTED` when the path to the skill or `SKILL.md` is a
/// symbolic link, `NOT_A_DIRECTORY`, an I/O error when `SKILL.md` cannot be
/// read, and `INVALID_FRONTMATTER` or `INVALID_SKILL_NAME` from the shared
/// frontmatter parser.
pub fn check(skill_dir: &Path) -> Result<Vec<AgentLoad>> {
    let facts = read_facts(skill_dir)?;
    Ok(rows(per_skill_rules(&facts)))
}

/// `check` plus the notes for activating this skill for `agent` in a project
/// (the activation preview, §3): CX-3 when activating for Codex, and CU-3
/// (Cursor sees it too) when activating for Claude or Codex.
pub fn check_for_activation(skill_dir: &Path, agent: &str) -> Result<Vec<AgentLoad>> {
    if !crate::agents::SUPPORTED.contains(&agent) {
        return Err(Error::new("INVALID_AGENT", "Unsupported agent"));
    }
    let facts = read_facts(skill_dir)?;
    let mut fired = per_skill_rules(&facts);
    if agent == "codex" {
        fired.push(Rule::Cx3);
    }
    if matches!(agent, "claude" | "codex") {
        fired.push(Rule::Cu3);
    }
    Ok(rows(fired))
}

fn per_skill_rules(facts: &Facts) -> Vec<Rule> {
    let mut fired = Vec::new();
    let description = facts.description.chars().count();
    let listing = description
        + facts
            .when_to_use
            .as_deref()
            .map_or(0, |text| text.chars().count());
    if listing > CLAUDE_LISTING_CHARS {
        fired.push(Rule::Cl1);
    }
    if facts.lines > SKILL_MD_LINES {
        fired.push(Rule::Cl2);
    }
    if facts.disable_model_invocation {
        fired.extend([Rule::Cl4, Rule::Cx2, Rule::Cu2]);
    }
    let matches_directory = facts.directory_name.as_deref() == Some(facts.name.as_str());
    let name_characters = facts
        .name
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !name_characters || !matches_directory {
        fired.push(Rule::Cu1);
    }
    let name_length = facts.name.chars().count();
    if !name_characters
        || !matches_directory
        || !(1..=NAME_CHARS).contains(&name_length)
        || facts.name.starts_with('-')
        || facts.name.ends_with('-')
        || facts.name.contains("--")
    {
        fired.push(Rule::As1);
    }
    // The single 1,024-character limit Kinana already applies to
    // descriptions (import and proposal validation); not a second number.
    // `build::description_fits` checks that a description survives the
    // frontmatter round trip, not its length, so it does not answer AS-2.
    if description > crate::agent_runner::DESCRIPTION_LIMIT {
        fired.push(Rule::As2);
    }
    if description < SHORT_DESCRIPTION_CHARS {
        fired.push(Rule::St1);
    }
    if facts.links.iter().any(|link| !links_inside(facts, link)) {
        fired.push(Rule::St2);
    }
    // AS-3 and ST-3 share the condition "longer than 500 lines"; one
    // suggestion is shown, never both (L4). Without reference files ST-3 is
    // the more specific advice and replaces AS-3; with them, AS-3 stays.
    if facts.lines > SKILL_MD_LINES {
        if has_reference_files(facts) {
            fired.push(Rule::As3);
        } else {
            fired.push(Rule::St3);
        }
    }
    if facts.evals_invalid {
        fired.push(Rule::St4);
    }
    fired
}

/// Whether a relative link from SKILL.md names an entry inside the skill
/// directory. Resolved from the text against the file list read earlier: a
/// path that leaves the directory, or passes through a link, is not inside,
/// and nothing outside is looked at.
fn links_inside(facts: &Facts, link: &str) -> bool {
    match inside(Path::new(link)) {
        None => false,
        Some(path) if path.as_os_str().is_empty() => true,
        Some(path) => facts.files.contains(&path) || facts.directories.contains(&path),
    }
}

/// A supporting file: any regular file other than SKILL.md and evals.json at
/// the root, outside hidden names (such as `.DS_Store` or `.git`).
fn has_reference_files(facts: &Facts) -> bool {
    facts.files.iter().any(|path| {
        path != Path::new("SKILL.md")
            && path != Path::new(crate::evals::EVALS_FILE)
            && !path
                .components()
                .any(|component| component.as_os_str().to_string_lossy().starts_with('.'))
    })
}

fn rows(mut fired: Vec<Rule>) -> Vec<AgentLoad> {
    fired.sort();
    fired.dedup();
    let mut rows: Vec<AgentLoad> = Vec::new();
    for agent in [
        LoadAgent::Claude,
        LoadAgent::Codex,
        LoadAgent::Cursor,
        LoadAgent::Any,
    ] {
        let findings: Vec<Finding> = fired
            .iter()
            .map(|rule| rule.spec())
            .filter(|spec| spec.agent == agent)
            .map(finding)
            .collect();
        if findings.is_empty() {
            continue;
        }
        let status = if agent == LoadAgent::Any {
            Effect::Hint
        } else {
            findings
                .iter()
                .map(|finding| finding.effect)
                .filter(|effect| *effect != Effect::Hint)
                .max()
                .unwrap_or(Effect::Loads)
        };
        rows.push(AgentLoad {
            agent,
            status,
            findings,
        });
    }
    rows
}

fn finding(spec: &RuleSpec) -> Finding {
    let sourced = matches!(spec.category, Category::Docs | Category::Spec);
    Finding {
        rule: spec.rule,
        category: spec.category,
        effect: spec.effect,
        source: sourced.then(|| spec.source.unwrap_or_default().to_string()),
        read_on: sourced.then(|| spec.read_on.unwrap_or_default().to_string()),
    }
}

fn read_facts(skill_dir: &Path) -> Result<Facts> {
    // The same rule as hashing and the audit: no symbolic link anywhere in
    // the path to the skill, so the check never leaves through a link.
    let root = hash::checked_absolute_path(skill_dir)?;
    if !hash::checked_metadata(&root)?.is_dir() {
        return Err(Error::new(
            "NOT_A_DIRECTORY",
            format!("Skill path is not a directory: {}", root.display()),
        ));
    }
    let manifest_path = root.join("SKILL.md");
    if !hash::checked_metadata(&manifest_path)?.is_file() {
        return Err(Error::new(
            "UNSUPPORTED_FILE",
            format!(
                "SKILL.md is not a regular file: {}",
                manifest_path.display()
            ),
        ));
    }
    #[cfg(test)]
    crate::swap_hook::reached("SKILL.md");
    // From here on the skill is read through the opened directory, never
    // through a link put in place after the checks above (review §6).
    let dir = crate::evals::open_skill(&root)?;
    let text = crate::evals::read_manifest(&dir, &manifest_path)?;
    let (manifest, mapping) = crate::frontmatter::parse_skill_mapping(&text)?;
    let when_to_use = match &mapping["when_to_use"] {
        Yaml::String(value) => Some(value.trim().to_string()),
        _ => None,
    };
    let (files, directories) = list_entries(&dir)?;
    let evals_invalid = evals_invalid(&dir, &manifest.name)?;
    Ok(Facts {
        directory_name: root
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_string),
        name: manifest.name,
        description: manifest.description,
        when_to_use,
        disable_model_invocation: matches!(
            mapping["disable-model-invocation"],
            Yaml::Boolean(true)
        ),
        lines: text.lines().count(),
        links: relative_links(body(&text)),
        files,
        directories,
        evals_invalid,
    })
}

/// ST-4: whether `evals.json` is present and invalid, from the reader in
/// `evals.rs` (which reads that one file only, and nothing outside).
fn evals_invalid(root: &crate::pinned::Dir, skill_name: &str) -> Result<bool> {
    Ok(matches!(
        crate::evals::read_in(root, skill_name)?,
        crate::evals::Evals::Invalid { .. }
    ))
}

/// The regular files and the directories inside `root`, as paths relative to
/// it, reached without passing through a symbolic link. A link is neither
/// listed nor followed (L3), so a link target never counts as present. Each
/// directory is listed from its own descriptor, opened from the root one
/// component at a time without following a link (review §6): a directory
/// swapped for a link after it was listed is not entered.
fn list_entries(root: &crate::pinned::Dir) -> Result<(BTreeSet<PathBuf>, BTreeSet<PathBuf>)> {
    use crate::pinned::Kind;
    let mut files = BTreeSet::new();
    let mut directories = BTreeSet::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(relative) = pending.pop() {
        #[cfg(test)]
        if !relative.as_os_str().is_empty() {
            crate::swap_hook::reached("directory");
        }
        let Some(dir) = root.descend(&relative)? else {
            directories.remove(&relative);
            continue;
        };
        for (name, kind) in dir.entries()? {
            let path = relative.join(name);
            match kind {
                Kind::Directory => {
                    pending.push(path.clone());
                    directories.insert(path);
                }
                Kind::File => {
                    files.insert(path);
                }
                Kind::Link | Kind::Other => {}
            }
        }
    }
    Ok((files, directories))
}

/// `target`, relative to the skill root, resolved from its text alone, or
/// `None` when it leaves the skill directory.
fn inside(target: &Path) -> Option<PathBuf> {
    let mut resolved = PathBuf::new();
    for component in target.components() {
        match component {
            Component::Normal(part) => resolved.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                if !resolved.pop() {
                    return None;
                }
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(resolved)
}

/// The Markdown body: what follows the closing frontmatter delimiter (the
/// parser already accepted the frontmatter).
fn body(text: &str) -> &str {
    let mut offset = 0;
    for (number, line) in text.split_inclusive('\n').enumerate() {
        offset += line.len();
        if number > 0 && line.trim_end() == "---" {
            return &text[offset..];
        }
    }
    ""
}

/// The relative link targets in a Markdown body: inline links and images
/// (`[text](target)`, `![alt](target)`) and reference definitions
/// (`[label]: target`), outside fenced code blocks and code spans. A target
/// with a scheme (`https:`, `mailto:`), an absolute path or only a fragment
/// is not relative. The fragment and query are dropped and `%XX` is decoded.
fn relative_links(body: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    for line in body.lines() {
        let trimmed = line.trim_start();
        if let Some((marker, length)) = fence_marker(trimmed) {
            match fence {
                None => fence = Some((marker, length)),
                Some((open, open_length)) if open == marker && length >= open_length => {
                    fence = None
                }
                Some(_) => {}
            }
            continue;
        }
        if fence.is_some() {
            continue;
        }
        let text = without_code_spans(line);
        if let Some(target) = reference_definition(text.trim_start()) {
            targets.push(target);
            continue;
        }
        inline_targets(&text, &mut targets);
    }
    targets
        .into_iter()
        .filter_map(|target| relative_target(&target))
        .collect()
}

fn fence_marker(line: &str) -> Option<(char, usize)> {
    let marker = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let length = line.chars().take_while(|c| *c == marker).count();
    (length >= 3).then_some((marker, length))
}

/// The line with every code span (text between backticks) left out.
fn without_code_spans(line: &str) -> String {
    line.split('`')
        .enumerate()
        .filter(|(index, _)| index % 2 == 0)
        .map(|(_, part)| part)
        .collect::<Vec<_>>()
        .join(" ")
}

/// `[label]: target`, not a footnote (`[^1]: text`).
fn reference_definition(line: &str) -> Option<String> {
    let rest = line.strip_prefix('[')?;
    let close = rest.find("]:")?;
    let label = &rest[..close];
    if label.is_empty() || label.starts_with('^') || label.contains('[') {
        return None;
    }
    first_target(rest[close + 2..].trim_start())
}

fn inline_targets(line: &str, targets: &mut Vec<String>) {
    let mut rest = line;
    while let Some(start) = rest.find("](") {
        rest = &rest[start + 2..];
        if let Some(target) = first_target(rest) {
            targets.push(target);
        }
    }
}

/// The destination at the start of `text`: `<...>` up to `>`, or else up to
/// whitespace or the `)` that closes the link, with balanced parentheses.
fn first_target(text: &str) -> Option<String> {
    if let Some(rest) = text.strip_prefix('<') {
        return rest.find('>').map(|end| rest[..end].to_string());
    }
    let mut depth = 0usize;
    let mut end = text.len();
    for (index, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => {
                end = index;
                break;
            }
            ')' => depth -= 1,
            c if c.is_whitespace() => {
                end = index;
                break;
            }
            _ => {}
        }
    }
    let target = &text[..end];
    (!target.is_empty()).then(|| target.to_string())
}

fn relative_target(target: &str) -> Option<String> {
    if target.starts_with(['#', '/', '\\']) || has_scheme(target) {
        return None;
    }
    let path = target.split(['#', '?']).next().unwrap_or_default();
    let decoded = percent_decoded(path);
    (!decoded.is_empty()).then_some(decoded)
}

/// `scheme:` as in RFC 3986: a letter, then letters, digits, `+`, `-`, `.`.
fn has_scheme(target: &str) -> bool {
    target.split_once(':').is_some_and(|(scheme, _)| {
        let mut chars = scheme.chars();
        chars.next().is_some_and(|c| c.is_ascii_alphabetic())
            && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    })
}

/// `%XX` decoded; anything that is not a valid escape or valid UTF-8 after
/// decoding is kept as written.
fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && let Some(value) = bytes
                .get(index + 1..index + 3)
                .and_then(|hex| std::str::from_utf8(hex).ok())
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(value);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT: AtomicU64 = AtomicU64::new(0);

    /// A private directory under the real (not linked) temporary directory.
    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            let base = std::env::temp_dir().canonicalize().unwrap();
            loop {
                let path = base.join(format!(
                    "kinana-agent-load-{:x}-{:x}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |elapsed| elapsed.as_nanos()),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                if fs::create_dir(&path).is_ok() {
                    return Self(path);
                }
            }
        }
        /// A skill directory `name` with the given frontmatter lines and body.
        fn skill(&self, directory: &str, frontmatter: &str, body: &str) -> PathBuf {
            let path = self.0.join(directory);
            fs::create_dir_all(&path).unwrap();
            fs::write(
                path.join("SKILL.md"),
                format!("---\n{frontmatter}\n---\n{body}"),
            )
            .unwrap();
            path
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const HEALTHY: &str = "name: healthy-skill\ndescription: Reviews pull requests for correctness bugs and missing tests";

    fn fired(rows: &[AgentLoad]) -> Vec<&'static str> {
        rows.iter()
            .flat_map(|row| row.findings.iter().map(|finding| finding.rule.id()))
            .collect()
    }

    fn lines(count: usize) -> String {
        "line\n".repeat(count)
    }

    #[test]
    fn a_healthy_skill_fires_nothing() {
        let scratch = Scratch::new();
        let skill = scratch.skill("healthy-skill", HEALTHY, "# Use\nShort body.\n");
        assert_eq!(check(&skill).unwrap(), vec![]);
    }

    #[test]
    fn cl1_fires_above_1536_combined_characters_only() {
        let scratch = Scratch::new();
        // 3 lines of frontmatter delimiters are not counted; only the values.
        let at = format!(
            "name: at-limit\ndescription: {}\nwhen_to_use: {}",
            "d".repeat(1000),
            "w".repeat(536)
        );
        let skill = scratch.skill("at-limit", &at, "");
        assert!(!fired(&check(&skill).unwrap()).contains(&"CL-1"));
        let over = format!(
            "name: over-limit\ndescription: {}\nwhen_to_use: {}",
            "d".repeat(1000),
            "w".repeat(537)
        );
        let skill = scratch.skill("over-limit", &over, "");
        let rows = check(&skill).unwrap();
        assert_eq!(fired(&rows), vec!["CL-1"]);
        assert_eq!(rows[0].agent, LoadAgent::Claude);
        assert_eq!(rows[0].status, Effect::LoadsWithCaveat);
        assert_eq!(rows[0].findings[0].source.as_deref(), Some(CLAUDE_SOURCE));
        assert_eq!(
            rows[0].findings[0].read_on.as_deref(),
            Some(READ_2026_11_28)
        );
    }

    #[test]
    fn cl2_and_as3_fire_above_500_lines_only() {
        let scratch = Scratch::new();
        // Frontmatter (4 lines) plus the body makes the whole file's count.
        let skill = scratch.skill("healthy-skill", HEALTHY, &lines(496));
        assert_eq!(
            fs::read_to_string(skill.join("SKILL.md"))
                .unwrap()
                .lines()
                .count(),
            500
        );
        assert_eq!(check(&skill).unwrap(), vec![]);
        let skill = scratch.skill("healthy-skill", HEALTHY, &lines(497));
        // With a reference file, AS-3 is the one suggestion (ST-3 is not).
        fs::write(skill.join("reference.md"), "Details\n").unwrap();
        let rows = check(&skill).unwrap();
        assert_eq!(fired(&rows), vec!["CL-2", "AS-3"]);
        // CL-2 is advice: Claude still loads the skill.
        assert_eq!(rows[0].agent, LoadAgent::Claude);
        assert_eq!(rows[0].status, Effect::Loads);
        assert_eq!(rows[0].findings[0].effect, Effect::Hint);
        assert_eq!(rows[1].agent, LoadAgent::Any);
        assert_eq!(rows[1].status, Effect::Hint);
        assert_eq!(rows[1].findings[0].category, Category::Spec);
    }

    #[test]
    fn disable_model_invocation_fires_cl4_cx2_and_cu2() {
        let scratch = Scratch::new();
        let skill = scratch.skill(
            "healthy-skill",
            &format!("{HEALTHY}\ndisable-model-invocation: true"),
            "",
        );
        let rows = check(&skill).unwrap();
        assert_eq!(fired(&rows), vec!["CL-4", "CX-2", "CU-2"]);
        let status: Vec<_> = rows.iter().map(|row| (row.agent, row.status)).collect();
        assert_eq!(
            status,
            vec![
                (LoadAgent::Claude, Effect::Loads),
                (LoadAgent::Codex, Effect::LoadsWithCaveat),
                (LoadAgent::Cursor, Effect::Loads),
            ]
        );
        // Only the YAML boolean counts; false and a string do not.
        for value in ["false", "\"true\""] {
            let skill = scratch.skill(
                "healthy-skill",
                &format!("{HEALTHY}\ndisable-model-invocation: {value}"),
                "",
            );
            assert_eq!(check(&skill).unwrap(), vec![], "{value}");
        }
    }

    #[test]
    fn cu1_and_as1_fire_for_name_characters_or_a_different_directory() {
        let scratch = Scratch::new();
        for (directory, name) in [
            ("Review_Tool", "Review_Tool"),
            ("other-directory", "review-tool"),
        ] {
            let skill = scratch.skill(
                directory,
                &format!("name: {name}\ndescription: Reviews pull requests for correctness bugs"),
                "",
            );
            let rows = check(&skill).unwrap();
            assert_eq!(fired(&rows), vec!["CU-1", "AS-1"], "{name}");
            assert_eq!(rows[0].agent, LoadAgent::Cursor);
            assert_eq!(rows[0].status, Effect::ContradictsDocs);
        }
    }

    #[test]
    fn as1_alone_covers_the_specification_only_name_rules() {
        let scratch = Scratch::new();
        let long = "a".repeat(65);
        for name in ["-review", "review-", "re--view", long.as_str()] {
            let skill = scratch.skill(
                name,
                &format!(
                    "name: \"{name}\"\ndescription: Reviews pull requests for correctness bugs"
                ),
                "",
            );
            assert_eq!(fired(&check(&skill).unwrap()), vec!["AS-1"], "{name}");
        }
        let at = "a".repeat(64);
        let skill = scratch.skill(
            &at,
            &format!("name: {at}\ndescription: Reviews pull requests for correctness bugs"),
            "",
        );
        assert_eq!(check(&skill).unwrap(), vec![]);
    }

    #[test]
    fn as2_uses_the_existing_1024_limit() {
        assert_eq!(crate::agent_runner::DESCRIPTION_LIMIT, 1024);
        let scratch = Scratch::new();
        for (count, expected) in [(1024, vec![]), (1025, vec!["AS-2"])] {
            let skill = scratch.skill(
                "healthy-skill",
                &format!("name: healthy-skill\ndescription: {}", "ب".repeat(count)),
                "",
            );
            assert_eq!(fired(&check(&skill).unwrap()), expected, "{count}");
        }
    }

    #[test]
    fn activation_notes_fire_cx3_and_cu3_for_the_right_agents() {
        let scratch = Scratch::new();
        let skill = scratch.skill("healthy-skill", HEALTHY, "");
        assert_eq!(
            fired(&check_for_activation(&skill, "codex").unwrap()),
            vec!["CX-3", "CU-3"]
        );
        assert_eq!(
            fired(&check_for_activation(&skill, "claude").unwrap()),
            vec!["CU-3"]
        );
        assert_eq!(check_for_activation(&skill, "cursor").unwrap(), vec![]);
        assert_eq!(
            check_for_activation(&skill, "pi").unwrap_err().reason_code,
            "INVALID_AGENT"
        );
        let rows = check_for_activation(&skill, "claude").unwrap();
        assert_eq!(rows[0].agent, LoadAgent::Cursor);
        assert_eq!(rows[0].status, Effect::Loads);
        // The plain check never carries an activation note.
        assert_eq!(check(&skill).unwrap(), vec![]);
    }

    #[test]
    fn every_rule_has_one_sourced_row_with_a_verbatim_quote() {
        for rule in Rule::ALL {
            let rows: Vec<_> = RULES.iter().filter(|spec| spec.rule == rule).collect();
            assert_eq!(rows.len(), 1, "{rule:?}");
            let spec = rows[0];
            assert!(!spec.quote.is_empty());
            // Docs and spec rules carry their source; style rules have none
            // and never touch a load status.
            match spec.category {
                Category::Docs | Category::Spec => assert!(spec.source.is_some()),
                Category::Style => {
                    assert_eq!(spec.source, None);
                    assert_eq!(spec.agent, LoadAgent::Any);
                    assert_eq!(spec.effect, Effect::Hint);
                }
            }
            assert_eq!(
                serde_json::to_value(rule).unwrap(),
                serde_json::Value::String(spec.id.into())
            );
        }
        assert_eq!(RULES.len(), Rule::ALL.len());
    }

    /// 0.9 acceptance 22 (SPEC «C18»): every implemented docs or spec rule
    /// has its quote, its source and its own read date; CL-2 and CL-4 were
    /// read again on 2026-12-06, and their quotes are in that day's evidence
    /// word for word. Style rules are Kinana's own wording: no source, no date.
    #[test]
    fn c1_each_rule_has_quote_date_source() {
        let is_date = |date: &str| {
            date.len() == 10
                && date.char_indices().all(|(at, c)| match at {
                    4 | 7 => c == '-',
                    _ => c.is_ascii_digit(),
                })
        };
        for spec in RULES {
            assert!(!spec.quote.trim().is_empty(), "{}", spec.id);
            match spec.category {
                Category::Docs | Category::Spec => {
                    assert!(spec.source.is_some_and(|s| !s.is_empty()), "{}", spec.id);
                    let date = spec.read_on.expect(spec.id);
                    assert!(is_date(date), "{}: {date}", spec.id);
                    let expected = match spec.rule {
                        Rule::Cl2 | Rule::Cl4 => "2026-12-06",
                        _ => "2026-11-28",
                    };
                    assert_eq!(date, expected, "{}", spec.id);
                    // The contract carries the same date.
                    assert_eq!(finding(spec).read_on.as_deref(), Some(expected));
                    assert_eq!(finding(spec).source.as_deref(), spec.source);
                }
                Category::Style => {
                    assert_eq!(spec.read_on, None, "{}", spec.id);
                    assert_eq!(finding(spec).read_on, None);
                }
            }
        }
        let evidence = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../docs/evidence/0.9/c18/claude-skills-2026-12-06.txt"),
        )
        .unwrap();
        assert!(evidence.contains("source: https://code.claude.com/docs/en/skills\n"));
        assert!(evidence.contains("fetched: 2026-12-06T"));
        // The HTML marks code with <code>; the quotes with backticks.
        let text = evidence.replace("<code>", "`").replace("</code>", "`");
        for rule in [Rule::Cl2, Rule::Cl4] {
            let spec = rule.spec();
            assert_eq!(spec.source, Some(CLAUDE_SOURCE));
            assert!(text.contains(spec.quote), "{}", spec.id);
        }
    }

    #[test]
    fn st1_fires_below_40_characters_only() {
        let scratch = Scratch::new();
        for (description, expected) in [
            ("d".repeat(39), vec!["ST-1"]),
            ("d".repeat(40), vec![]),
            // Characters, not bytes: 39 Arabic letters are still short.
            ("ب".repeat(39), vec!["ST-1"]),
        ] {
            let skill = scratch.skill(
                "healthy-skill",
                &format!("name: healthy-skill\ndescription: {description}"),
                "",
            );
            let rows = check(&skill).unwrap();
            assert_eq!(fired(&rows), expected, "{description}");
            if let Some(row) = rows.first() {
                assert_eq!(
                    serde_json::to_value(row).unwrap(),
                    serde_json::json!({
                        "agent": "any",
                        "status": "hint",
                        "findings": [{"rule": "ST-1", "category": "style", "effect": "hint"}]
                    })
                );
            }
        }
    }

    #[test]
    fn st2_fires_for_a_relative_link_to_a_missing_file() {
        let scratch = Scratch::new();
        let present = "\
[Guide](reference/guide.md) and ![Diagram](<assets/flow chart.png> \"Flow\")
[Section](reference/guide.md#usage) [Encoded](assets/flow%20chart.png) [Folder](reference/)
[Root](./SKILL.md) [Anchor](#use) [Web](https://example.com/missing.md) [Mail](mailto:a@b.c)
[Absolute](/etc/hosts)
[ref]: reference/guide.md
[^1]: missing-footnote.md is text, not a link
```
[Inside a fence](fenced-missing.md)
```
Code spans are not links: `[x](span-missing.md)`
";
        let skill = scratch.skill("healthy-skill", HEALTHY, present);
        fs::create_dir_all(skill.join("reference")).unwrap();
        fs::create_dir_all(skill.join("assets")).unwrap();
        fs::write(skill.join("reference/guide.md"), "Guide\n").unwrap();
        fs::write(skill.join("assets/flow chart.png"), "png").unwrap();
        assert_eq!(check(&skill).unwrap(), vec![]);
        for missing in [
            "[Missing](reference/other.md)",
            "![Missing](images/none.png)",
            "[ref]: missing.md",
            // Leaves the skill directory: never looked at, never present.
            "[Up](../outside/SKILL.md)",
            // Case matters: the listing is compared exactly.
            "[Case](Reference/guide.md)",
        ] {
            let skill = scratch.skill("healthy-skill", HEALTHY, &format!("{present}{missing}\n"));
            assert_eq!(fired(&check(&skill).unwrap()), vec!["ST-2"], "{missing}");
        }
    }

    // Symbolic links: Unix only (independent review §9).
    #[cfg(unix)]
    #[test]
    fn st2_does_not_follow_a_link_inside_the_skill() {
        let scratch = Scratch::new();
        let outside = scratch.skill("outside", HEALTHY, "");
        fs::write(outside.join("notes.md"), "Notes\n").unwrap();
        let skill = scratch.skill("healthy-skill", HEALTHY, "[Notes](linked/notes.md)\n");
        std::os::unix::fs::symlink(&outside, skill.join("linked")).unwrap();
        // The target exists outside, through the link; it does not count.
        assert_eq!(fired(&check(&skill).unwrap()), vec!["ST-2"]);
    }

    /// Swap `path` for a symbolic link to `target`, now: a directory is
    /// moved aside next to it, a file removed. Already a link: left as is.
    #[cfg(unix)]
    fn swap_for_link(path: &Path, target: &Path) {
        let metadata = fs::symlink_metadata(path).unwrap();
        if metadata.file_type().is_symlink() {
            return;
        }
        if metadata.is_dir() {
            let name = path.file_name().unwrap().to_string_lossy();
            fs::rename(path, path.with_file_name(format!(".{name}-real"))).unwrap();
        } else {
            fs::remove_file(path).unwrap();
        }
        std::os::unix::fs::symlink(target, path).unwrap();
    }

    /// Run `read` with the hook at `point` swapping `path` for a link to
    /// `target` every time it is reached; how many swaps were made.
    #[cfg(unix)]
    fn with_swap<T>(
        point: &'static str,
        path: &Path,
        target: &Path,
        read: impl FnOnce() -> T,
    ) -> (T, usize) {
        use std::cell::Cell;
        use std::rc::Rc;
        let swaps = Rc::new(Cell::new(0));
        let (path, target, counted) = (path.to_path_buf(), target.to_path_buf(), swaps.clone());
        crate::swap_hook::set(move |reached| {
            if reached == point {
                swap_for_link(&path, &target);
                counted.set(counted.get() + 1);
            }
        });
        let result = read();
        crate::swap_hook::clear();
        (result, swaps.get())
    }

    /// Verification of ab2ab08 (owner, 2026-11-28), deterministic: at the
    /// point between C18's check of SKILL.md and its reading, the file is
    /// swapped for a link to another skill's, every time. It is never read
    /// through the link.
    #[cfg(unix)]
    #[test]
    fn skill_md_swapped_for_a_link_between_check_and_read_is_not_read() {
        let scratch = Scratch::new();
        let outside = scratch.skill(
            "outside",
            "name: outside-skill\ndescription: Not this skill at all, somewhere else",
            "",
        );
        let skill = scratch.skill("healthy-skill", HEALTHY, "Body\n");
        let (result, swaps) = with_swap(
            "SKILL.md",
            &skill.join("SKILL.md"),
            &outside.join("SKILL.md"),
            || read_facts(&skill),
        );
        assert_eq!(swaps, 1, "the point was not reached");
        assert!(
            !result
                .as_ref()
                .is_ok_and(|facts| facts.name == "outside-skill"),
            "read SKILL.md through the link"
        );
    }

    /// The same for a subdirectory: listed as a directory, then swapped for
    /// a link to a directory outside before it is entered, every time. It is
    /// never listed through the link.
    #[cfg(unix)]
    #[test]
    fn a_directory_swapped_for_a_link_between_listing_and_entering_is_not_listed() {
        let scratch = Scratch::new();
        let outside = scratch.skill(
            "outside",
            "name: outside-skill\ndescription: Not this skill at all, somewhere else",
            "",
        );
        fs::write(outside.join("secret.md"), "Outside\n").unwrap();
        let skill = scratch.skill("healthy-skill", HEALTHY, "Body\n");
        fs::create_dir(skill.join("refs")).unwrap();
        fs::write(skill.join("refs/notes.md"), "Notes\n").unwrap();
        let (result, swaps) = with_swap("directory", &skill.join("refs"), &outside, || {
            read_facts(&skill)
        });
        assert_eq!(swaps, 1, "the point was not reached");
        let facts = result.unwrap();
        assert!(
            !facts.files.contains(Path::new("refs/secret.md")),
            "listed refs through the link: {:?}",
            facts.files
        );
    }

    #[test]
    fn st3_replaces_as3_without_reference_files_and_only_one_shows() {
        let scratch = Scratch::new();
        let skill = scratch.skill("healthy-skill", HEALTHY, &lines(600));
        // SKILL.md alone, plus files that are not reference material.
        fs::write(
            skill.join(crate::evals::EVALS_FILE),
            r#"{"skill_name": "healthy-skill", "evals": []}"#,
        )
        .unwrap();
        fs::write(skill.join(".DS_Store"), "x").unwrap();
        fs::create_dir(skill.join(".git")).unwrap();
        fs::write(skill.join(".git/config"), "x").unwrap();
        let rows = check(&skill).unwrap();
        assert_eq!(fired(&rows), vec!["CL-2", "ST-3"]);
        let any = rows.iter().find(|row| row.agent == LoadAgent::Any).unwrap();
        assert_eq!(any.findings.len(), 1);
        assert_eq!(any.findings[0].category, Category::Style);
        // A reference file anywhere inside: AS-3, still a single suggestion.
        fs::create_dir(skill.join("references")).unwrap();
        fs::write(skill.join("references/api.md"), "API\n").unwrap();
        assert_eq!(fired(&check(&skill).unwrap()), vec!["CL-2", "AS-3"]);
        // At 500 lines neither fires.
        let skill = scratch.skill("healthy-skill", HEALTHY, &lines(496));
        assert_eq!(check(&skill).unwrap(), vec![]);
    }

    #[test]
    fn st4_fires_for_an_invalid_evals_file_only() {
        let scratch = Scratch::new();
        let skill = scratch.skill("healthy-skill", HEALTHY, "");
        let evals = skill.join(crate::evals::EVALS_FILE);
        // Absent, then valid: nothing.
        assert_eq!(check(&skill).unwrap(), vec![]);
        fs::write(
            &evals,
            r#"{"skill_name": "healthy-skill", "evals": [{"id": 1, "prompt": "Review", "expected_output": "Bugs"}]}"#,
        )
        .unwrap();
        assert_eq!(check(&skill).unwrap(), vec![]);
        // Each invalid reason fires ST-4.
        for text in [
            "not json",
            r#"{"skill_name": "other-skill", "evals": []}"#,
            r#"{"skill_name": "healthy-skill", "evals": [{"id": 1}]}"#,
            r#"{"skill_name": "healthy-skill", "evals": [{"id": 1, "prompt": "a", "expected_output": "", "files": ["../x"]}]}"#,
        ] {
            fs::write(&evals, text).unwrap();
            let rows = check(&skill).unwrap();
            assert_eq!(fired(&rows), vec!["ST-4"], "{text}");
            assert_eq!(rows[0].agent, LoadAgent::Any);
            assert_eq!(rows[0].findings[0].category, Category::Style);
        }
    }

    #[test]
    fn style_suggestions_never_change_a_load_status() {
        let scratch = Scratch::new();
        let skill = scratch.skill(
            "healthy-skill",
            "name: healthy-skill\ndescription: Short",
            &format!("[Missing](none.md)\n{}", lines(600)),
        );
        let rows = check(&skill).unwrap();
        assert_eq!(fired(&rows), vec!["CL-2", "ST-1", "ST-2", "ST-3"]);
        let claude = rows
            .iter()
            .find(|row| row.agent == LoadAgent::Claude)
            .unwrap();
        assert_eq!(claude.status, Effect::Loads);
        assert!(rows.iter().all(|row| row.agent != LoadAgent::Codex));
        assert!(rows.iter().all(|row| row.agent != LoadAgent::Cursor));
    }

    #[test]
    fn link_targets_are_parsed_from_the_text() {
        assert_eq!(
            relative_links("[a](x.md) [b](y.md \"t\") [c](<z z.md>) [d](f(1).md)\n"),
            vec!["x.md", "y.md", "z z.md", "f(1).md"]
        );
        assert_eq!(
            relative_links("[a](http://x) [b](#y) [c](/z) [d]()\n"),
            Vec::<String>::new()
        );
        assert_eq!(
            relative_links("~~~\n[a](x.md)\n~~~\n[b](y.md)\n"),
            vec!["y.md"]
        );
        assert_eq!(percent_decoded("a%20b%2"), "a b%2");
        assert_eq!(body("---\nname: a\n---\nrest\n"), "rest\n");
    }

    #[test]
    fn rows_serialize_to_the_agent_load_contract_shape() {
        let scratch = Scratch::new();
        let skill = scratch.skill(
            "healthy-skill",
            &format!("{HEALTHY}\ndisable-model-invocation: true"),
            "",
        );
        let rows = check(&skill).unwrap();
        let value = serde_json::to_value(&rows).unwrap();
        assert_eq!(
            value[1],
            serde_json::json!({
                "agent": "codex",
                "status": "loads_with_caveat",
                "findings": [{
                    "rule": "CX-2",
                    "category": "docs",
                    "effect": "loads_with_caveat",
                    "source": "learn.chatgpt.com/docs/build-skills",
                    "read_on": "2026-11-28"
                }]
            })
        );
        let back: Vec<AgentLoad> = serde_json::from_value(value).unwrap();
        assert_eq!(back, rows);
    }

    // Symbolic links: Unix only (independent review §9).
    #[cfg(unix)]
    #[test]
    fn a_linked_skill_or_skill_md_is_refused_and_never_followed() {
        let scratch = Scratch::new();
        let outside = scratch.skill("outside", HEALTHY, &lines(600));
        let link = scratch.0.join("linked-skill");
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        assert_eq!(check(&link).unwrap_err().reason_code, "SYMLINK_REJECTED");
        let skill = scratch.0.join("healthy-skill");
        fs::create_dir(&skill).unwrap();
        std::os::unix::fs::symlink(outside.join("SKILL.md"), skill.join("SKILL.md")).unwrap();
        assert_eq!(check(&skill).unwrap_err().reason_code, "SYMLINK_REJECTED");
    }

    #[test]
    fn the_check_writes_nothing() {
        let scratch = Scratch::new();
        let skill = scratch.skill(
            "Other_Name",
            &format!(
                "name: Bad_Name\ndescription: {}\ndisable-model-invocation: true",
                "x".repeat(1100)
            ),
            &lines(600),
        );
        let before = hash::hash_directory(&scratch.0).unwrap();
        assert!(!check(&skill).unwrap().is_empty());
        assert!(!check_for_activation(&skill, "codex").unwrap().is_empty());
        assert_eq!(hash::hash_directory(&scratch.0).unwrap(), before);
    }
}
