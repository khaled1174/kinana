# Kinana 0.6.1 beta

## Highlights

Kinana 0.6.0 was not released, so 0.6.1 is the first public release with the 0.6 features. Kinana 0.6 shows how well each skill works with your agents. Agents can report a skill that failed (experimental), each skill shows whether Claude Code, Codex and Cursor can load it, and the vault makes skills easier to browse by category, overlap and use across projects. 0.6.1 adds fixes for Pi classification, unsaved settings, vault repair, backup addresses, skill updates and protected folders. This beta requires an Apple Silicon Mac running macOS 27.0 or later.

## What's new in 0.6

- **Skill health reports.** Turn on skill health for a project and an agent in Projects. An agent can then record what it tried, what it expected, what happened and a suggested fix with `kinana report`. It is off by default, and you confirm before turning it on. Reports stay on this Mac. Fields that may hold a secret are withheld before saving, and storage is capped at 90 days.
- **A Skill health section in skill details.** It shows recent reports as plain text and never runs them. It also shows agent compatibility, style suggestions and the skill's `evals.json` tests, which are listed but not run. `kinana health <skill-id> --json` returns the same information and never writes.
- **Agent compatibility.** Kinana checks each skill against the documented loading rules of Claude Code, Codex and Cursor, and the project activation preview flags a skill an agent may not load. These checks are hints: they never block activation or change the security audit.
- **Browse by category.** Choose one or more categories in the vault to see their skills together.
- **Pi 1.7.0.** Pi 1.7.0 is accepted for classification alongside 1.5.2 and 1.6.1, with the same isolation checks. Its default model changed for three providers (`ant-ling`, `cloudflare-workers-ai` and `cloudflare-ai-gateway`); a changed default needs a new confirmation.
- **Skills that may overlap.** The former "Same function" tab lists pairs of skills with the reason they were suggested. Mark a pair as alternatives in a bundle, or skip it.
- **Skill use across projects.** Projects shows how many scanned projects each skill is active in, with the list of those projects. Local skills that Kinana does not manage are listed separately.

## Fixes in 0.6.1

- **Pi gets exactly what you confirmed.** With Pi as the classification agent, the classify window shows the Pi provider and model the request goes to. If the Pi settings, a skill's text, or the other skill data sent with the request change after the preview, classification stops before anything is sent and shows a new preview. A Pi settings change made while classification is starting also stops it before the request leaves. With local keyword classification, the window says so instead of mentioning an agent.
- **No classification with settings you have not saved.** The classify buttons now wait while any setting on the screen is unsaved, not only the agent and Pi settings: Claude settings (also when hidden), automatic approval, categories, definitions and rules, scan folders, the vault path and the backup address. The "Saved" notice disappears as soon as you edit a field. After a save or an undo, the rules field shows the saved rules at once.
- **Vault repair keeps late changes.** If a file, a staging folder or Git's index changes while `kinana doctor --repair` runs, the repair stops with `DOCTOR_REPAIR_STALE` and keeps the newer version. What the repair replaces stays reachable in its backup folder; for a vault on another disk, that folder's `ORIGINALS.txt` says where on that disk.
- **No passwords in the backup address.** An address with a password is now refused for SSH and every other transport, not only HTTPS, also when the password contains `/`. HTTPS addresses with a token are refused as before. An address saved earlier that holds credentials is hidden in Settings with a notice, and its Git setting stays unchanged until you replace it.
- **Skill updates keep a local Git folder.** If a skill contains its own `.git` folder (at any depth), an update that would replace the skill's files stops and asks you to move that folder first, because undo cannot restore it. An update that only advances the source reference keeps the folder and says so.
- **Protected folders are recognized on any disk.** Kinana now compares the folder itself, not how its path is spelled, when it protects your home folder, the vault, agents' global skill folders and imported sources. On a disk that ignores letter case, a differently capitalized path to a protected folder is refused as a project or scan folder.

All six issues are also in 0.4.0-beta.

## Other fixes in 0.6

- **No silent switch of the classification agent.** Settings could show Pi turned on and chosen as the agent, unsaved, while "Classify all skills" ran the saved agent (Claude), and the classify window mentioned your Claude Code limits whatever the agent. Now the classify buttons wait for a save while settings on the screen are unsaved, and name the saved agent. The Pi section says that turning Pi on only makes it available, with a "Make Pi the classification agent" button. The classify window names the agent that will run and where the choice came from, and mentions Claude only when Claude will run. This issue is also in 0.4.0-beta.
- **Pi as the classification agent.** With "Pi — experimental" chosen as the classification agent, Settings still showed the Claude Code model list (Default, sonnet, haiku, opus, full model name). Pi never received that choice. The list is now hidden when Pi is the agent, and a line points to the "Pi — experimental" section, where the Pi model is set. This issue is also in 0.4.0-beta.

## Install

Open `Kinana-0.6.1-beta-arm64.dmg` and drag **Kinana.app** to **Applications**. Launch it from there. On first launch, macOS may ask you to confirm opening an app downloaded from the internet.

## Verify

Keep the disk image, `SHA256.txt`, and `THIRD_PARTY_NOTICES.md` in the same folder. Run `shasum -a 256 -c SHA256.txt` to check the disk image and notices. The app and disk image are Developer ID signed and notarized.

## Known issues

- Level 1 of skill health is experimental: `kinana report` works, but an agent may not send a report on its own. You can ask it to send one. In the live acceptance test, the agent did not load the Kinana router when a skill failed, so it did not send a report by itself.
- Windows is not part of this release. Kinana 0.6 is for Apple Silicon Macs only.
- Agent compatibility uses the agents' documented rules as read on 2026-11-28. Two rules that depend on a project's total skill budget are not checked yet.
