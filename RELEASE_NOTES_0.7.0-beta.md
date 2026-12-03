# Kinana 0.7 beta

## Highlights

Kinana 0.7 lets you try a newer Pi release safely, lets Claude Code learn about skill health from your project, and fixes many issues found in a full review of the app. This beta requires an Apple Silicon Mac running macOS 27.0 or later.

## What's new in 0.7

- **Run an unreviewed Pi release in isolation.** When Pi updates to a version Kinana has not reviewed yet, classification no longer just refuses it. After you confirm that exact version ("Run it isolated" in the classify window, or `--pi-unreviewed <version>` in the CLI), Kinana runs it inside a macOS sandbox. Pi can then read only what it needs, cannot write outside its task folder, cannot run other programs, and can reach only your chosen provider's address from a fixed list in Kinana. Your Pi sign-in file stays read-only during that run, and only the provider key Pi needs is passed on. A self-check runs first and Kinana refuses the run if any check fails. Reviewed Pi versions run as before.
- **Skill health line for Claude Code (experimental).** In a project's details, under the Claude level, you can let Kinana add a short block to `CLAUDE.local.md` that tells Claude Code it may report a failing skill with `kinana report`. It is off by default, you see the exact text before anything is written, and "Remove the line from CLAUDE.local.md" takes it out again byte for byte. Kinana does not write it when the project relies on `AGENTS.md` alone, because Claude Code would then stop reading `AGENTS.md`. Only the app writes this line; the CLI never does.
- **One model list that follows the agent.** With Pi as the classification agent, the classification section shows Pi's provider and model lists, the same ones as in the Pi section, instead of Claude's model list.
- **"Go to section" works from the keyboard.** The link to the Pi section is now a real button: Enter and Space move to that section.
- **Reading commands never write the index.** `list`, `search`, `show`, `doctor` without repair, `outdated` and every preview that you have not confirmed answer without creating or changing Kinana's index. Before the first index build they answer from memory with the same result.

## Other changes in 0.7

**Classification and Pi**
- A long skill no longer stops a Pi batch: Pi's size limit now allows for the request Pi repeats in its output. A skill that is still too long is skipped, the batch goes on, and the result names every skipped skill. The message names the agent that actually ran.
- The 120-second limit now applies to each skill, not to each agent: in automatic mode Pi gets only the time Claude left for that skill.
- After you choose "Approve and classify through Pi" while resuming, the run continues through Pi straight away. The window shows Pi with its provider and model, and does not ask a second time.
- Starting a classification checks that the text to be sent and the automatic approval setting are still the ones the preview showed; if either changed, Kinana asks you to look again.
- Batch review selects at most 200 skills at a time, with a note explaining the limit.

**Secrets**
- More secrets stay hidden in audit excerpts and stored findings: values after `--pass`, `--cookie` or `-b`, `Cookie:` headers, sentences like "password is …", known token shapes (such as `ghp_`, `AKIA`, `sk-ant-`, `xoxb-`), and credentials inside web addresses. The audit rules move to version 6, so existing audits show "audited with older rules" with their excerpts hidden until you confirm the re-audit. Kinana 0.6.1 reads version 6 audits without error.
- A backup remote address accepts a user name only when it is a plain name (letters, digits, `.`, `_`, `-`, up to 39 characters, not a known token prefix). Anything else before `@` is refused.

**Vault and sources**
- When a source update's cancel comes too late (the update is already being saved), the window follows the update to its end and refreshes the vault.
- After an undo whose refresh of the skills or index failed, a second undo is refused until you run `kinana build` and `kinana doctor --rebuild-index`, so it can no longer reverse the first undo.
- Projects on network disks (SMB, AFP, NFS, WebDAV) are refused before anything is written, with a message naming the folder. A disk that refuses a safe-write step now gets a message naming the step and the path, and no staging folder is left behind.

**Claude Code router**
- The router passes the token from the activation preview, so an activation whose plan changed after you approved it is refused instead of applied. An unchanged router installed by 0.6 is upgraded automatically.

## Fixes from the full 0.7 review

**Classification and Pi**
- Accepting one improved description saves exactly the text you read. If it changed after you opened it, Kinana asks you to look again.
- Undoing an automatic approval reverts only that approval. If something newer was saved since, Kinana refuses instead of reverting the newer change. After you undo it inside the classify window, the vault no longer offers an Undo that would bring the approval back.
- Overlap suggestions from Pi name the other skill instead of a number.
- A Pi failure with a known cause (for example not signed in, or a usage limit) shows that cause even when Pi exits with an error.
- Cancelling right between two skills keeps the skills already classified.
- The file Kinana uses to remember a passed Pi isolation check is written safely even if something else placed a link at that name.

**Projects, skill health and secrets**
- Activating a skill in a new project keeps any extra settings in Kinana's project list, and a project folder name that the list could not read back is refused before anything is written.
- One project that cannot be checked no longer hides your whole project list; it shows a notice instead. A skill's "Used by" list says when a project could not be checked instead of showing "None".
- Skipping a pair of overlapping skills waits for other Kinana writes like every other change.
- Turning skill health down reports the same number of reports the preview showed, and the health card resets when you switch projects.
- Reading a skill's health no longer reaches the skill's source folder (which may be a network disk).
- A risky skill is refused by `kinana use` and `kinana adopt --yes` before anything is written, including the index.
- Error details, agent replies quoted in errors, and stored audit findings and health reports are checked against the secret rules again when shown, so text that looks like a secret (including a password or token inside a web address) stays hidden.

**Vault, sources and backups**
- A recorded source folder that Kinana cannot read (for example a locked folder) no longer blocks activating skills in unrelated projects.
- A `.git` file inside a skill (as in a Git worktree or submodule) is treated like a `.git` folder: an update that would replace the skill's files stops and explains why.
- An update that turns a skill folder into a single file now completes and can be undone.
- Updating a skill keeps the permissions of the skill folder and its record, and importing a private skill keeps it private in the vault.
- The setup preview is bound to the disk you chose; if that disk is replaced before you confirm, Kinana asks again.
- The backup preview warns about local paths also when they remain only in the vault's history.
- Rebuilding the index keeps the record of a skill copy on a disk that is not connected.
- When undoing a failed activation cannot reach a file (for example the disk was removed), the error names that file and the staging folder.

**Desktop app**
- A finished project, import or settings job no longer blocks the next one until the app restarts. A failed import setup frees its slot right away.
- Choosing another vault waits while settings are being saved or a scan is running, and a job that already finished no longer blocks it. After a start-up problem is resolved, the window and every command use the same vault.
- A start-up error disappears once its cause is gone, and the router or audit review opens once per request instead of every time Settings opens.
- If you leave Settings while a save is running, the result still applies.
- A failed search no longer leaves the previous results selectable; a failed skill detail read shows the error instead of loading forever; the open skill panel refreshes after a classification that only skipped skills.
- Bundle cards and the Undo offer belong to the vault they came from and disappear when you choose another vault; Undo is not offered again after you used it.
- The bundle editor is locked while a save runs, and a warning about the index after saving stays visible.
- Category names such as `settings` or `constructor` show as typed; folder paths with a backslash in a name show correctly.

## Install

Open `Kinana-0.7.0-beta-arm64.dmg` and drag **Kinana.app** to **Applications**. Launch it from there. On first launch, macOS may ask you to confirm opening an app downloaded from the internet.

## Verify

Keep the disk image, `SHA256.txt`, and `THIRD_PARTY_NOTICES.md` in the same folder. Run `shasum -a 256 -c SHA256.txt` to check the disk image and notices. The app and disk image are Developer ID signed and notarized.

## Known issues

- A suggested description can contain restrictions that are not in the skill. Review the differences before you accept it, or turn off automatic approval.
- The skill health line for Claude Code is experimental and its live acceptance test has not run yet.
- A Claude reply about a too-long input can be shown as a used-up usage limit, which stops the batch. A fix waits for real Claude Code error messages.
- Network drives (SMB/NFS/AFP) are not supported in 0.7 for projects or the vault; support for projects is planned for 0.8.
- Windows is not part of this release. Kinana 0.7 is for Apple Silicon Macs only.
