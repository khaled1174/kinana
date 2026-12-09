# Kinana 0.10 beta

## Highlights

Kinana 0.10 makes **Suggest an improvement** more useful and closes the known gaps in its checks. Punctuation at the end of a word no longer blocks an edit. A link to a file that is really in the skill can now be approved. The checks also refuse words that mix writing systems and new symbols. The security check gains a rule for commands that Claude Code runs when it loads a skill. The source update preview now shows the check of the skill as built. This beta requires an Apple Silicon Mac running macOS 27.0 or later.

## What's new in 0.10

### Suggest an improvement

- **Punctuation at the end of a word.** `.` `:` `;` `,` `!` and `?` at the end of a word count as punctuation, not as part of the word. So "before you start." can be approved.
- **What still marks a new word.** A new word is refused if it is not already a word of the skill's current `SKILL.md` and it has one of these:
  - a `.` followed by a letter or a digit;
  - a `:` between letters or digits;
  - a `/`, `@` or `=` anywhere.
  So `evil.com`, a new `SKILL.md`, `a/b` and `x=y` are refused.
- **Links to the skill's own files.** The request now includes the list of the skill's file names (names only, at most 100). It does not include their contents. A new path is allowed only if it is a regular file in the skill's folder. Symbolic links, `..` and absolute paths are not allowed. Kinana checks the folder again at approval.
- **Mixed writing systems and new symbols.** A new word that mixes writing systems (Unicode UTS #39) is refused. Punctuation or a symbol outside ASCII in new text is refused unless the same character is already in `SKILL.md`. Arabic alone, with or without diacritics, passes, and so does English alone.
- **Lengthening marks inside a word.** A modifier letter inside a word, between two letters of the same writing system, passes even when the skill does not have it. This covers the Arabic tatweel in الـمهارة and the Japanese `ー` in データ.
- **A hint for names that start with a dot.** A new word such as `.env` is not refused. The review now shows a hint next to it. The hint does not change approval or the security check.
- **The size estimate is calibrated.** The estimate for Claude is calibrated on the live calls of the 0.9 acceptance test. It is still marked as a preliminary estimate.
- **Approved edits are checked again.** Each time Kinana applies approved edits, it checks each replacement again against the rules above. This happens at build time, in `kinana health`, in the source update preview and in the app. If a replacement is now refused, Kinana builds the skill without the approved edits and warns `IMPROVEMENT_NO_LONGER_APPLIES`, with the reason `protected_line`. The approved edits stay saved until you revert them.

### Security check

- **Commands that run when a skill loads.** A new rule, **dynamic_context**, marks a skill **risky** if its `SKILL.md` has a line that Claude Code runs as a shell command when it loads the skill. This covers `` !`…` `` and ```` ```! ```` blocks. It also covers a placeholder (`$ARGUMENTS`, `$1`, `${NAME}`) written right before `` !` ``, or between a `!` and a backtick. A placeholder in inline code, such as `` `$ARGUMENTS` ``, is not flagged. The rules version is now 7. Kinana 0.8 and 0.9 can read audits stored with version 7.

### Source updates

- **The preview shows the check of the skill as built.** If a source update would make the skill as built risky, the preview shows that check. It also lists the projects that link the skill. **Confirm** stays off and shows the reason, as in **Suggest an improvement**. In the CLI, an update that cannot be confirmed is previewed with the reason instead of failing.

## Other changes

- **Safer folder changes in projects.** Removing an empty folder and the exclusive rename are now done relative to the open folder, like the other staging steps in 0.9.

## Install

Open `Kinana-0.10.0-beta-arm64.dmg` and drag **Kinana.app** to **Applications**. Launch it from there. On first launch, macOS may ask you to confirm opening an app downloaded from the internet.

## Verify

Keep the disk image, `SHA256.txt` and `THIRD_PARTY_NOTICES.md` in the same folder. Run `shasum -a 256 -c SHA256.txt` to check the disk image and the notices. The app and the disk image are signed with a Developer ID and notarized.

## Known issues

- **Review the coloured words before you approve.** The protected-line check does not read plain prose. An instruction written as ordinary words (for example, one telling the agent to install a package) is not refused. It shows as coloured words in the review.
- **Ordinary words can be refused.** Some common words are refused when they are not already in the skill: ones with `.` or `:` between letters or digits (`e.g.`, `10:30`, `Node.js`, `README.md`), ones with punctuation or symbols outside ASCII (`Don’t`, `—`, `→`, `°C`), and a Japanese word that ends with `ー` (サーバー). The review says why.
- **A mark already in the skill lets a link through.** If the skill already has a mark outside ASCII, such as the Japanese full stop `。`, a new link written with that mark in place of the dot is not refused.
- **Modifier letters that look like a dot pass between Latin letters.** A modifier letter between two letters of one writing system passes, which is what lets الـمهارة and データ through. Some of these look like punctuation, such as `ˑ` and `ː` (dots), `ꜘ` (a slash) and `ꜝ` (an exclamation mark). So `evilˑcom` is not refused. The review colours it as a new word.
- **Some other characters that look like a dot are not refused.** This covers some letters and digits of other writing systems placed between digits, such as Lisu, Canadian syllabics, and the Arabic-Indic or Persian zero. It also covers `ꞏ`.
- **A link written with percent encoding is not refused**, for example `evil%2ecom`.
- **A tatweel before a Latin word is refused**, as in `الـAPI`, because it is not between two letters of one writing system.
- **Unusual line breaks.** A form feed, vertical tab or next-line character already in the body of `SKILL.md` splits a word before the check.
- **The approved description counts as text of the skill.** When Kinana checks approved edits again after a source update, the approved description is read as part of the current `SKILL.md`. A word that the new source removed can then still pass. The fix is planned for 0.11.
- **dynamic_context: open questions.** Whether some other placeholder forms can start a command at load has not been tested with a live model. This includes a placeholder that is not next to `!` or a backtick but whose value holds both, a value of `$ARGUMENTS` that ends in a space, and a placeholder after a `!` with no backtick next to it (`!$1`) whose value starts with a backtick.
- **0.8 and 0.9 with a vault from 0.10.** Their `refresh-audit` offers to lower a skill flagged by the new rule from **risky** to **clean**, because they do not know the rule. If you accept there, 0.10 checks the skill again.
- **Suggest an improvement was tested with a live model on three synthetic skills only**, in 0.9 and again in 0.10. The size estimate is preliminary. It is calibrated on the three calls of 0.9, which did not include the list of file names that 0.10 sends.
- 0.7 and 0.8 ignore approved improvements. If either rebuilds the vault, the skill is built without the edit until 0.9 or later builds it again.
- A vault on a network disk is not supported.
- On a network disk, a lost connection in the middle of a write was simulated, not tested on a real disk.
- The skill health line for Claude Code is experimental, and its live acceptance test has not run yet.
- If Claude replies that an input is too long, Kinana can show it as a used-up usage limit, which stops the batch. A fix needs real Claude Code error messages.
- The quote check reads only the copied sentence. A restriction or a condition in another sentence of the skill, for example "Only when the user asks." just above it, does not stop the automatic approval and gives no hint. This is one reason automatic approval is off by default. Use the **Approved automatically, not reviewed** filter if you turn it on.
- Windows is not part of this release. Kinana 0.10 is for Apple Silicon Macs only.
