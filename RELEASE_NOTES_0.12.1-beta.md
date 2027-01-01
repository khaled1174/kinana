# Kinana 0.12.1 beta

## Faster in large vaults

The times below were measured on synthetic vaults and repositories on an Apple M4 Mac.

- **The app.** Selecting a skill, opening its preview, the favorites, audit and state filters, typing in search while a large skill is open, and the first opening of Settings take less time in a large vault.
- **The command line.** Each command reads the vault once and checks the index in one pass. `scan` asks Git once per repository instead of once per skill. `refresh-audit` reads each text once. `doctor` and repairs open the repository once.
- **Update checks.** `outdated` and the app's update check ask each source which commit its branch or tag names, up to eight sources at once, and download only the sources that may have changed. Checking 100 unchanged repositories took 6.7 s instead of 57.5 s on a local Git server with 50 ms latency.
- **Install from a GitHub link.** Adding or updating one skill from a large repository fetches only the folders of the needed skills. From a 63 MB repository, adding one skill took 3.2 s instead of 15.6 s.
- **Bulk classification.** Claude Code is asked about up to four skills at the same time, with one separate request per skill and the same content as before. With a stand-in agent that takes 4 s per skill, 50 skills took 55 s instead of 209 s. Pi stays one skill at a time.
- **Import.** Confirming an import audits each file once, and a folder that holds several skills is refused before any audit.
- **While an agent runs,** Kinana uses less processor time to watch its processes.

## Security hardening

- **Command line output.** Names, descriptions, file contents, agent proposals and Git messages are written by others. In text output, control, direction-override and invisible characters in them are now written as `\u{..}`. JSON output is unchanged.
- **Git settings of a vault.** Kinana starts no program that a vault's own Git settings name. Hooks set in the configuration, text converters and signature programs are ignored, and Kinana never fetches an object the vault lacks. This matters only when the `.git` folder of a vault came from someone else, or someone else can write to it.

## Reliability

- A Git process that stops responding during a scan, or while the approval history is read, is ended after a time of silence instead of being waited for without end.
- An update check gives up a source whose server sends nothing for 30 seconds.

## Install and verify

Requires an Apple Silicon Mac running macOS 27.0 or later. Download `Kinana-0.12.1-beta-arm64.dmg`, `SHA256.txt` and `THIRD_PARTY_NOTICES.md` into the same folder. Run `shasum -a 256 -c SHA256.txt` there and check that both files pass. Open the disk image, drag **Kinana.app** to **Applications**, and launch it from there. The app and disk image are signed with Developer ID and notarized by Apple.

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
