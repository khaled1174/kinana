# Kinana 0.9 beta

## Highlights

Kinana 0.9 adds **Suggest an improvement** to a skill's health section. An agent suggests a small edit to the skill's `SKILL.md` or its description. The edit must be backed by your reports or by rules that fire on the skill. You review it, with a security check before and after, and nothing is written until you approve it. After approval, Kinana follows how the skill does, and you can revert the edit at any time. This beta requires an Apple Silicon Mac running macOS 27.0 or later.

## What's new in 0.9

- **Suggest an improvement.** In **Skill health**, the new button asks the isolated agent for a limited edit of the `SKILL.md` body, of the description, or of both. It is available only when there is something to base it on: a **Failed** or **Partly** report, or a compatibility or style rule that fires on the skill.
  - **Nothing is sent before you confirm.** First you see the provider, the model, an estimate of the request size, and the reports and rules that will be sent. The whole `SKILL.md` body and the active description are sent, with the reports after withholding. No project name or path and no other file is sent. Then Kinana makes one call, with one retry at most if the reply is not valid.
  - **Every edit needs evidence that Kinana checks itself.** Each edit names the reports or rules it is based on. A quote from a report must appear in that report. A rule must fire on the skill before the edit. If even one piece of evidence does not check out, the whole proposal cannot be approved. It is shown for reading only, with the reason for each piece of evidence.
  - **Limits.** At most 5 replacements, at most 2,000 characters of new text in each, and at most 80 lines added and removed in total. Each replacement must match exactly one place in the current text. Hidden or reordering characters are refused, and so is a carriage return left alone.
  - **Security check before and after.** The review shows the security check of the skill as built, before and after the edit. If the edit makes it worse, Kinana lists the new or stronger findings. **Approve** stays off until you tick **I understand that the check got worse**.
  - **Approval is one commit.** **Approve** writes one commit, `Apply improvement for <id>`, which `kinana undo` reverts. The source in `skills/<id>/` is not changed. The edit is kept in `meta/<id>.toml` and applied each time the skill is built. A proposal is never approved automatically, and approval is possible only from the app.
  - **When the source changes.** If a source update means a replacement no longer applies, Kinana builds the skill from the new source without any of the approved edits. It then warns `IMPROVEMENT_NO_LONGER_APPLIES` and names the round and the replacement. The warning shows in the build, in the source update preview and in `kinana health --json`. The approved edits stay saved until you revert them.
  - **Follow-up.** After approval, the health section compares your reports before and after the last approval, over two windows of the same length (at most 30 days). With at least 3 reports after approval, it shows **Worse** if the share of **Failed** and **Partly** reports went up.
  - **Revert the improvement.** **Revert the improvement** puts `meta/<id>.toml` back as it was before the approval and rebuilds the skill, in a new commit that `kinana undo` can also revert. If the skill changed after the approval, Kinana refuses with `IMPROVEMENT_CHANGED_SINCE` and lists every changed file with the commits that changed it.
- **`kinana health --json`** has an `improvement` field: whether a proposal is waiting, the approved rounds, and the follow-up.
- **Read dates for each compatibility rule.** Each rule now has its own date for when its source was read, instead of one date shared by all rules. CL-2 and CL-4 were read again on 2026-12-06; the other rules keep 2026-11-28.

## Checks in Suggest an improvement

- **Protected lines are refused outright.** **Suggest an improvement** refuses, with `IMPROVEMENT_PROTECTED_LINE` and no way to approve it, any replacement in the body or the description that:
  - holds one of `` ` `` `$` `|` `<` `>` `\` `&`, or touches a line inside a code fence or an indented code line;
  - adds a word with `.` `/` `:` `@` or `=` that is not already a word of the skill's current `SKILL.md`;
  - adds a word that Unicode compatibility normalization (NFKC) would change, or a character that canonical normalization turns into another one.
  The refusal names the reason for each replacement.
- **New words are coloured.** In the review, every word of an edit that is not already in the skill is coloured, with a note. The colour is for you to read; it does not decide anything.
- **A project that links the skill.** When an edit would make a skill risky while a project uses it by link, the review now says so before **I understand that the check got worse**. It names the projects and asks you to switch them to a copy or turn the skill off there. **Approve** stays off until then. The same check now applies to **Revert the improvement** and to accepting a waiting description.
- **Paths in reports are hidden from the model.** Absolute paths in report text are replaced with `~` or `<path>` before they are sent.

## Other changes

- **Automatic approval of descriptions is written down.** A new vault gets `auto_approve_descriptions = false` in `box.toml`. A vault from 0.8 without the line gets it in its own commit, `Record auto_approve_descriptions = false in box.toml`, before the first commit that 0.9 makes. Opening the vault with 0.7 or 0.8 then keeps automatic approval off.
- **Safer writes to projects.** When Kinana stages a skill into a project, it now creates folders and links and sets permissions relative to the open project folder. It no longer resolves the path again for each step.

## Install

Open `Kinana-0.9.0-beta-arm64.dmg` and drag **Kinana.app** to **Applications**. Launch it from there. On first launch, macOS may ask you to confirm opening an app downloaded from the internet.

## Verify

Keep the disk image, `SHA256.txt` and `THIRD_PARTY_NOTICES.md` in the same folder. Run `shasum -a 256 -c SHA256.txt` to check the disk image and the notices. The app and the disk image are signed with a Developer ID and notarized.

## Known issues

- **Review the coloured words before you approve.** The protected-line check does not read plain prose. An instruction written as ordinary words (for example, one telling the agent to install a package) is not refused; it shows as coloured words in the review.
- **Suggest an improvement was tested with a live model on three synthetic skills only.** The size estimate is preliminary, because it is not calibrated on live calls of this feature yet.
- When a source update makes the copy of a skill as built risky, the update preview still shows the source's own check. You cannot confirm the update from the app, and in the CLI `--allow-risky` is required without the findings being listed.
- 0.7 and 0.8 ignore approved improvements. If either rebuilds the vault, the skill is built without the edit until 0.9 builds it again.
- A vault on a network disk is not supported.
- On a network disk, a lost connection in the middle of a write was simulated, not tested on a real disk.
- The skill health line for Claude Code is experimental, and its live acceptance test has not run yet.
- If Claude replies that an input is too long, Kinana can show it as a used-up usage limit, which stops the batch. A fix needs real Claude Code error messages.
- The quote check reads only the copied sentence. A restriction or a condition in another sentence of the skill, for example "Only when the user asks." just above it, does not stop the automatic approval and gives no hint. This is one reason automatic approval is off by default; use the **Approved automatically, not reviewed** filter if you turn it on.
- Windows is not part of this release. Kinana 0.9 is for Apple Silicon Macs only.
