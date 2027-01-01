![An emerald quiver holding four arrows with code, document, gear, and shield motifs against a navy background](docs/assets/hero.png)

# Kinana

**Kinana — a quiver for your AI agent skills.**

[![Version 0.12.1 beta](https://img.shields.io/badge/version-0.12.1--beta-0F5C4A)](https://github.com/khaled1174/kinana/releases/tag/v0.12.1-beta)
[![Platform macOS arm64](https://img.shields.io/badge/macOS-arm64-334155)](#install)
[![MIT license](https://img.shields.io/badge/license-MIT-334155)](LICENSE)
[![Beta release](https://img.shields.io/badge/status-beta-9A5B16)](RELEASE_NOTES_0.12.1-beta.md)

[Download 0.12.1 beta](https://github.com/khaled1174/kinana/releases/tag/v0.12.1-beta) · [Quick start](#quick-start) · [Documentation](#documentation) · [Known issues](#known-issues)

## What is Kinana?

Skills tend to pile up across agent folders and project repositories. Kinana brings the ones you choose into a personal vault on your Mac or an SMB share you choose. Scan and audit them in one place, classify them for easier browsing, and activate only the skills a project needs. The name *Kinana* means “quiver.”

## Latest updates

**Kinana 0.12.1 beta** is faster in large vaults. It checks sources for updates without downloading the unchanged ones, fetches only the needed folders of a large repository, and asks Claude Code about up to four skills at the same time. It also hardens the command line's output and the way Kinana runs Git on a vault. [Read the release notes](RELEASE_NOTES_0.12.1-beta.md).

**Kinana 0.12 beta** added vaults on SMB shares. Keep your skills and Git history on the share, activate copies in projects, and continue using those copies when the vault is disconnected. [Read the 0.12 release notes](RELEASE_NOTES_0.12.0-beta.md).

**English documentation:** The installation and migration guides, product specification, and CLI JSON contract are now available in English. [Browse the documentation](#documentation).

## Features

- **Scan and import.** Find skills in known agent folders, review duplicates and competing versions, then choose what to add. When you add a project, you can review and import its local skills without changing the project.
- **Install from a GitHub link.** Paste a link to a repository, a folder, or a skill's `SKILL.md`, preview what it contains, and add it to the vault. Nothing is downloaded before you press **Preview**, and nothing from the repository is run.
- **Review security findings.** See a risk level and inspect the file, line, and short excerpt behind a finding. Audit excerpts hide detected secret values. Preview imported skill text without running it.
- **Classify with your local agent.** Use Claude Code or opt in to experimental Pi support. Review the model and estimated input before confirming a run. Offline keyword classification is also available.
- **Approve descriptions.** Every suggested description waits for your review by default. If you turn automatic approval on in **Settings**, a description is approved only when every new sentence is copied word for word from the skill. High-risk proposals wait for you. You can approve selected proposals together.
- **Activate by project.** Link skills to the vault or copy them into a project. Save sets as bundles and reuse them across projects. Approve high-risk activations in the app.
- **Projects on network disks.** Activate, update and remove skills in a project on a network disk (SMB, NFS, AFP or WebDAV) after you consent for that project. **Copy** is the default there. Project consent is separate from your choice of vault.
- **Use an SMB vault.** Select an empty folder on a mounted SMB share. Kinana keeps the skills and Git history in an APFS disk image and the search index on your Mac. One Mac can open the vault at a time.
- **Use the optional router.** Ask Claude Code or Codex for suggestions from the vault and approve activation when you need it.
- **Check skill health.** See which agents can load each skill, its `evals.json` tests (listed, never run), and failure reports an agent sent with `kinana report` after you turned skill health on for a project (experimental, off by default).
- **Suggest an improvement.** From a skill's health section, ask your local agent for a small edit of `SKILL.md` or its description, backed by your failure reports or by rules that fire on the skill. Kinana checks the evidence and runs the security audit before and after the edit. Nothing is written until you approve it, and you can revert it later.
- **Undo vault changes.** Git records changes to the vault so you can undo the last one. Use deactivation to remove Kinana-managed links and copies from a project.

## How it works

Agent skill folders feed the scan. Review the audit, bring your selected skills into the vault, and classify them there. Activate skills for a project or use the optional router to ask for suggestions.

```mermaid
flowchart LR
    subgraph Discovery["Scan and review"]
        direction TB
        Folders["Agent skill folders"] --> Scan["Scan"]
        Scan --> Audit["Security audit"]
    end
    subgraph Organization["Organize"]
        direction TB
        Import["Confirm import"] --> Classify["Classify imported skills"]
        Classify --> Vault["Searchable vault"]
    end
    subgraph Project["Use in a project"]
        direction TB
        Router["Optional router for Claude Code and Codex"] --> Activate["Activate per project"]
        Activate --> Agents["Claude Code / Codex / Cursor editor"]
    end
    Discovery --> Organization
    Organization --> Project
```

## Security model

Kinana treats skill files as untrusted data and audits them without running their contents. Agent classification requires confirmation and runtime evidence that the isolated process stays within its text-only interface, without tools that act on files or run commands. Vault edits have a Git history.

```mermaid
flowchart LR
    subgraph Local["Local audit"]
        direction TB
        Content["Untrusted skill content"] --> Audit["Inspect without executing"]
        Audit --> Levels["Clean / Needs review / High risk"]
        Levels --> Offline["Local processing, no telemetry"]
    end
    subgraph Agent["Optional agent classification"]
        direction TB
        Confirm["User confirmation"] --> Isolate["Isolated agent with no action tools"]
        Isolate --> Verify["Verify restrictions at runtime"]
        Verify --> Schema["Validate the response schema"]
    end
    Local --> Agent
    Local --> History["Vault changes recorded in undoable Git commits"]
    Agent --> History
```

The audit flags patterns worth inspecting. A **Clean** result only means the audit found no signals under its current rules. Read unfamiliar skill instructions before activating them, including any files the skill tells the agent to run.

## Screenshots

Captured in the English desktop app with synthetic skills and projects.

| Vault | Skill details and audit |
| --- | --- |
| [![Vault showing searchable skills and audit indicators](docs/assets/vault.png)](docs/assets/vault.png) | [![High-risk skill details showing the audit reason, relative file and line, and excerpt](docs/assets/skill-audit.png)](docs/assets/skill-audit.png) |

| Classification preview | Projects |
| --- | --- |
| [![Classification dialog showing Claude Code and an input estimate before confirmation](docs/assets/classification.png)](docs/assets/classification.png) | [![Projects screen showing activated skills for a sample project](docs/assets/projects.png)](docs/assets/projects.png) |

## Install

Kinana requires **Apple Silicon (`arm64`)** and **macOS 27.0 or later**. The signed beta was verified on **macOS 27.2.1**.

1. From the [0.12.1 beta release page](https://github.com/khaled1174/kinana/releases/tag/v0.12.1-beta), download `Kinana-0.12.1-beta-arm64.dmg`, `SHA256.txt`, and `THIRD_PARTY_NOTICES.md`. Keep them together and run `shasum -a 256 -c SHA256.txt` from that folder to verify the downloads.
2. Open the disk image, drag **Kinana.app** to **Applications**, and eject the image.
3. Open Kinana from **Applications**. The beta is Developer ID signed and notarized. macOS may ask you to confirm the first launch of a downloaded app. If it instead reports that the app is damaged or the developer cannot be verified, recheck the download and keep Gatekeeper enabled. [Apple’s Gatekeeper guide](https://support.apple.com/en-us/102445)

## Quick start

1. Open Kinana and create a vault at `~/KinanaVault`, or select an existing vault.
2. Scan your agent skill folders. Read the audit findings and confirm the skills you want to bring into the vault.
3. Choose **Classify unclassified skills**, check the agent and estimate, and confirm. You can use offline keywords or skip this step.
4. Open **Projects**, choose a project, and activate individual skills or apply a bundle. If Kinana finds project-local skills, **Review and add** opens an optional import review.
5. If you want suggestions in Claude Code or Codex, preview and confirm the router installation in **Settings**, then start a new agent session.

## Supported agents

| Agent | Project activation | Classification | Router |
| --- | --- | --- | --- |
| Claude Code | Link or copy | Supported | Supported |
| Codex | Link or copy | Unavailable. Kinana cannot verify that Codex classification disallows local file reads. | Supported |
| Cursor editor | Link or copy | Unavailable | Unavailable |
| Pi | Unavailable | Experimental, off by default. Requires reviewed Pi **1.5.2**, **1.6.1** or **1.7.0**. Another version runs in a macOS sandbox after you confirm it. | Unavailable |

Codex and the Cursor editor share the project’s `.agents/skills/` directory. Both can see skills activated there.

## Documentation

| Guide | What it covers |
| --- | --- |
| [Installation](docs/installation.md) | Download verification, macOS setup, and first launch. |
| [Migration](docs/migration.md) | Moving from Skills Box to Kinana, recovery, and index compatibility. |
| [Product specification](docs/SPEC.md) | Workflows, security rules, and product behavior. |
| [CLI JSON contract](docs/cli-json.md) | Commands, output schemas, and error codes. |
| [0.12.1 beta release notes](RELEASE_NOTES_0.12.1-beta.md) | Changes in this release and cumulative known issues. |

## CLI

The CLI ships inside `Kinana.app`. These examples use the default vault and the current project directory. The last command previews a pending batch without calling a model.

```sh
KINANA=/Applications/Kinana.app/Contents/MacOS/kinana
"$KINANA" status --project "$PWD"
"$KINANA" suggest --project "$PWD"
"$KINANA" list --brief
"$KINANA" classify --pending --agent claude --dry-run
```

## Privacy

Kinana has no account system or telemetry. Your vault lives in `~/KinanaVault` by default. If you choose an SMB vault, its contents and Git history reside on that share. Audit, search and keyword classification run locally. Accessing a vault on a share requires a connection to that share. If you approve agent classification, the locally installed Claude Code or Pi uses your existing account or provider subscription and may send skill text and classification context to that provider. Remote imports, source update checks, and Git remote operations use the destinations you choose.

## Known issues

### New in 0.12.1

- **Bulk classification with Claude Code was tested with a stand-in agent only.** Kinana now asks about up to four skills at the same time, with one separate request per skill. Real Claude Code calls side by side, real usage limits and a sign-in refresh during such a run were not tested. After any failed call Kinana continues one skill at a time. When a run stops early, up to seven calls that were already made can be lost.
- **The product specification still says that bulk classification runs in sequence.** Its text was not changed for this release.
- **Ending `kinana` with Ctrl-C during a bulk classification can leave up to four agent processes running**, instead of one before. **Cancel** in the app ends them.
- **A Git process that hangs while the approval history is read is ended only after 10 minutes of silence.** A scanned folder's source hint is given up after 10 seconds. Saving, undo, repair and status still have no time limit.
- **An update check gives up a source whose server sends nothing for 30 seconds.** Behind a proxy that removes Git's newer protocol, a very long branch list on a slow line can be cut off by this limit.
- **A repository that changed costs one more request in an update check.** Skills imported by Kinana 0.10 or older are downloaded at every check until they are updated once.
- **A medium repository can take longer to add from a link.** In one measurement a 5 MB repository took 3.4 s instead of 2.5 s. When the short route is itself too large, up to about 260 MiB can be downloaded in total before the repository is refused.
- **Text output of the command line shows some characters in escaped form.** A backslash or a joined emoji inside a path is escaped, and a direction mark on a line with Latin digits only is shown as text. Piped text output is cleaned too. Use `--json` for exact content. A path with a line break inside an error message still starts a new line.
- **Hooks set in a vault's Git configuration no longer run**, like hook files before. In a vault that is a partial clone, `undo` and the automatic-approval check refuse when history is missing, instead of downloading it. Git older than 2.45 was simulated for this change, not run.
- **The speed changes were measured on synthetic vaults and repositories on one Apple M4 Mac.** They were not measured on SMB vaults, against the real GitHub, or with real agents.

### Network vaults and projects

- Only one Mac can open an SMB vault at a time. Close Kinana and finish any CLI previews before switching Macs. A failed detach can leave the vault locked. Reconnect from the original Mac first.
- Use an empty folder for a new SMB vault. Kinana cannot use a plain vault directory on a network drive directly. You can import its skills into a new vault.
- Skills from SMB vaults use copy mode. Linking and adopting existing project copies are unavailable for these vaults.
- An exact clone of a disk image retains its volume ID. Kinana can treat that clone as the original vault. Keep backup images separate from active vaults.
- Testing of the latest lock and mount changes used local simulations. The two-account workflow on a live SMB share remains unverified.
- While Kinana is checking a project's location, the activation dialog defaults to copying. Check the preview if you prefer a link to a local vault.

### Install from a GitHub link

- **A skill installed from a commit link never shows an update in the app.** Links to one commit (`tree/<commit>`, and GitHub's "Copy permalink" form) are saved as pinned to that commit, so a source update check always finds the skill unchanged. Only the CLI (`kinana update <id> --ref <ref>`) can change what the skill follows.
- **The limits on entry count and paths count the whole repository**, even for a link to one folder. The size limit counts what Kinana downloads: a repository over 128 MiB, refused before, is accepted when its commit data and the folders of the needed skills fit.
- **Git LFS content is never downloaded.** The preview only warns, and a pointer file of 1,024 bytes or more is not named.
- **A branch or tag name containing `/` cannot be used.** Write the commit SHA instead.
- **The preview of a very large skill has no time limit after the download.** **Cancel** works during it.
- **A temporary folder left by a crash is removed at the next GitHub fetch**, not when Kinana starts.
- **Kinana needs Git 2.36 or later** for GitHub links. With an older Git the fetch fails with a general error that does not name the version.

### Import preview and security check

- **The import preview is crowded.** It shows the path and every check result of each skill, but not the skill's description. There is no **Select all**.
- **The security check can rate a skill too high.** It reads binary font files as text, so it wrongly rates skills such as canvas-design as **risky**. It also counts links in license files as network access.

### Carried and updated

- **Review the coloured words before you approve.** The protected-line check does not read plain prose. An instruction written as ordinary words (for example, one telling the agent to install a package) is not refused. It shows as coloured words in the review.
- **Ordinary words can be refused.** Some common words are refused when they are not already in the skill: ones with `.` or `:` between letters or digits (`e.g.`, `10:30`, `Node.js`, `README.md`), ones with punctuation or symbols outside ASCII (`Don’t`, `—`, `→`, `°C`), and a Japanese word that ends with `ー` (サーバー). The review says why.
- **A mark already in the skill lets a link through.** If the skill already has a mark outside ASCII, such as the Japanese full stop `。`, a new link written with that mark in place of the dot is not refused.
- **Ten modifier letters still pass between Latin letters:** `ʼ` `ˇ` `ˉ` `ˊ` `ˋ` `ˍ` `ᴯ` `ᴻ` `ᵎ` `𐞀`. Their writing systems include Latin. A chain of them also passes, for example `evilˊˋcom`. The review colours it as a new word.
- **Some other characters that look like a dot are not refused.** This covers some letters and digits of other writing systems placed between digits, such as Lisu, Canadian syllabics, and the Arabic-Indic or Persian zero. It also covers `ꞏ`.
- **A link written with percent encoding is not refused**, for example `evil%2ecom`.
- **A tatweel before a Latin word is refused**, as in `الـAPI`, because it is not between two letters of one writing system.
- **Unusual line breaks.** A form feed, vertical tab or next-line character already in the body of `SKILL.md` splits a word before the check.
- **dynamic_context: open questions.** These have not been tested with a live model:
  - A placeholder that is not next to `!` or a backtick, but whose value holds both.
  - A value of `$ARGUMENTS` that ends in a space.
  - A placeholder after a `!` with no backtick next to it (`!$1`) whose value starts with a backtick.
  - A fence followed by placeholders and `!` in the middle of a line (```` text ```$1! ````) is not flagged, while ```` text ```! ```` is.
  - ```` ``$1! ```` at the start of a line becomes ```` ```! ```` when `$1` is a backtick.
  - A `~~~` fence followed by placeholders and `!` is not flagged.
- **Older versions with a vault from 0.11 or 0.12**
  - 0.8 and 0.9 do not know dynamic_context. Their `refresh-audit` offers to lower a skill it flags from **risky** to **clean**.
  - 0.10 uses the rules of version 7. Its `refresh-audit` offers to raise a skill with `` `$1! `` back to **risky**.

  If you accept in an older version, Kinana 0.11 and 0.12 check the skill again.
- **Suggest an improvement was tested with a live model on three synthetic skills only**, in 0.9 and again in 0.10. The size estimate is preliminary. It is calibrated on the three calls of 0.9, which did not include the list of file names that 0.10 sends.
- 0.7 and 0.8 ignore approved improvements. If either rebuilds the vault, the skill is built without the edit until 0.9 or later builds it again.
- On a network disk, a lost connection in the middle of a write was simulated, not tested on a real disk.
- The skill health line for Claude Code is experimental, and its live acceptance test has not run yet.
- If Claude replies that an input is too long, Kinana can show it as a used-up usage limit, which stops the batch. A fix needs real Claude Code error messages.
- The quote check reads only the copied sentence. A restriction or a condition in another sentence of the skill, for example "Only when the user asks." just above it, does not stop the automatic approval and gives no hint. This is one reason automatic approval is off by default. Use the **Approved automatically, not reviewed** filter if you turn it on.
- Windows is not part of this release. Kinana 0.12.1 is for Apple Silicon Macs only.

[Full 0.12.1 beta release notes](RELEASE_NOTES_0.12.1-beta.md)

## Roadmap

- Browse skills by category and see which ones are active across projects.
- Explain why Kinana suggests grouping two skills.
- Let users choose the classifier in the scan flow and edit proposals before approving them.
- Evaluate the next classification prompt and its description guidance against a labeled set.

## License

Kinana is released under the [MIT License](LICENSE). See [Third-party notices](THIRD_PARTY_NOTICES.md) for the bundled dependencies and their licenses.
