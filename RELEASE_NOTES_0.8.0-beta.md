# Kinana 0.8 beta

## Highlights

Kinana 0.8 lets you keep projects on a network disk, and makes suggested descriptions prove every new sentence with a quote from the skill itself. Automatic approval of descriptions is now off unless you turn it on. It also includes the fixes that were left over from 0.7. This beta requires an Apple Silicon Mac running macOS 27.0 or later.

## What's new in 0.8

- **Projects on network disks.** You can now activate, update and remove skills in a project on a network disk (SMB, NFS, AFP or WebDAV).
  - **Consent first.** The first time, Kinana explains that saving there is weaker than on this Mac's disk, and asks for your consent for that project. Your consent is kept for that project only, and you can withdraw it from the project page. In the CLI, add `--accept-network-project`, or use `kinana network-project --accept` and `--revoke`.
  - **Copy or link.** On a network disk, **Copy** is the default. **Link** is allowed, but Kinana warns you that a link points to the vault on this Mac, so it is broken from any other machine and from the disk's server itself.
  - **Safer saving.** When the disk refuses a full sync, Kinana writes each file to a temporary name first and then renames it. It then reads every file back and checks it. If anything fails, Kinana puts the project back as it was. The error names the step, the path and the system's message, and Kinana removes its staging folders every time.
  - **The vault stays on your Mac.** A vault on a network disk is still refused.
- **Automatic approval of descriptions is off by default.** After a classification, every suggested description waits for your review. You can turn automatic approval on in **Settings**; `box.toml` then holds `auto_approve_descriptions = true`. Earlier versions had it on by default without writing it in `box.toml`, so after this update it is off until you turn it on again.
- **Suggested descriptions must quote the skill.** Every sentence that the agent adds to a description, and that is not already in the original, now needs a quote from the skill's `SKILL.md` (after its header) or from its `references/` folder. With automatic approval on, a description is approved only when every new sentence is copied word for word, as a whole sentence, from one of those files; only spaces and line breaks may differ. A part of a sentence, a sentence reworded, or a list item without its list mark waits for your review. If the suggestion leaves out a sentence of the current description, it waits too. **Show differences** lists each new sentence with its quote, or with a warning when it is not supported. Under a sentence, it also shows hints when the sentence holds a negation, a restriction, a condition, or unusual characters that can hide a word. A hint never approves or stops a description.
- **Review what was approved for you.** A new filter, **Approved automatically, not reviewed**, lists the descriptions Kinana approved without you, including ones from earlier versions. Read each one, then choose **Keep this description** or go back to the original. In the CLI, use `kinana review --keep`.

## Fixes carried over from 0.7

**Classification**
- When Claude's reply for one skill goes over the output limit, Kinana skips that skill and continues the batch. The result names every skipped skill. Before, the whole batch stopped.
- In the CLI, the confirmation token now names the agent it was issued for. Resuming with that token continues with the same agent.

**Vault, sources and health**
- `kinana scan` ignores a `.git` folder at a skill's root, just as import and the index already did. A skill that is itself a Git repository now shows as a duplicate of its vault copy instead of as a variant.
- Skill health reads `evals/evals.json` with its `assertions` field first. If that file is missing, Kinana reads `evals.json` at the skill's root and its `expectations` field, and shows a warning.
- If you confirm a source update with an older preview after nothing is left to change, Kinana now refuses with `SOURCE_PREVIEW_STALE` and exit code 2. Before, it reported success.
- In **Skill health**, **Activate** is now disabled for a project that Kinana has not registered yet. A line under it explains that you need to activate a skill from Kinana first.
- The "project not registered" message disappears after a successful change made from the project window.
- When you remove a linked skill from a project, Kinana now removes the link only if it still points to the skill in your vault. A link that was changed to point anywhere else is left in place, and the error says so.

**Secrets and backups**
- In audit excerpts, a value after `-b` stays hidden unless the command is known not to take a cookie, such as `git checkout -b` or `tar -b`. Audit levels do not change.
- When a backup address is refused because of an `@` in its path, the message now suggests writing it as `%40`.

## Install

Open `Kinana-0.8.0-beta-arm64.dmg` and drag **Kinana.app** to **Applications**. Launch it from there. On first launch, macOS may ask you to confirm opening an app downloaded from the internet.

## Verify

Keep the disk image, `SHA256.txt` and `THIRD_PARTY_NOTICES.md` in the same folder. Run `shasum -a 256 -c SHA256.txt` to check the disk image and the notices. The app and the disk image are signed with a Developer ID and notarized.

## Known issues

- The quote check reads only the copied sentence. A restriction or a condition in another sentence of the skill, for example "Only when the user asks." just above it, does not stop the automatic approval and gives no hint. This is one reason automatic approval is off by default; use the **Approved automatically, not reviewed** filter if you turn it on.
- Opening the vault with 0.7 after 0.8 turns automatic approval back on, because 0.7 reads a missing setting as on.
- On a network disk, the test of a lost connection in the middle of a write was simulated. The full activation, update and removal cycle was tested on one real SMB share.
- A vault on a network disk is not supported.
- The skill health line for Claude Code is experimental, and its live acceptance test has not run yet.
- If Claude replies that an input is too long, Kinana can show it as a used-up usage limit, which stops the batch. A fix needs real Claude Code error messages.
- Windows is not part of this release. Kinana 0.8 is for Apple Silicon Macs only.
