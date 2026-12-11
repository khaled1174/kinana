# Kinana 0.11 beta

## Highlights

Kinana 0.11 can install a skill straight from a GitHub link. Paste the link, preview what it contains, and add it to the vault. Nothing is downloaded before you press **Preview**. The download has fixed limits and a time limit, and **Cancel** stops it. The security check of **Suggest an improvement** and the **dynamic_context** rule are also more precise. This beta requires an Apple Silicon Mac running macOS 27.0 or later.

## What's new in 0.11

### Install from a GitHub link

- **A new button.** The vault has an **Install from GitHub link** button. It opens the add window with the link field ready to paste into.
- **Nothing is downloaded before Preview.** Kinana checks the form of the link without the network. It downloads only after you press **Preview**.
- **Accepted links:**
  - the repository link, with or without `.git` at the end;
  - `tree/<branch or tag>/<path>`;
  - `tree/<commit>`;
  - `blob/<branch or tag>/<path>/SKILL.md`, which installs the skill's folder.

  GitHub is the only host. A branch name that contains `/` is refused, and the message suggests writing the commit SHA instead.
- **Limits.** The limits are the same as for a ZIP file:
  - the download is at most 128 MiB;
  - after checkout, at most 256 MiB and at most 10,000 files and folders;
  - paths are at most 64 levels deep and 1,024 bytes long;
  - the whole fetch takes at most 120 seconds.

  Each limit has its own error code. **Cancel** stops the download and removes the temporary folder.
- **What is never fetched or run.** Submodules are not fetched. Symbolic links that lead outside the repository are refused, the same way as when you import from a folder. The repository's own Git attributes are ignored, so the files are written exactly as stored in the commit. Nothing from the repository is run.
- **Git LFS.** A file stored with Git LFS arrives as a short pointer, not its content. The preview warns about this and names the skills that have such files.
- **After install.** The window says that the skill is waiting for classification. It also says that the description waits for your review, because automatic approval is off by default. **Follow updates** opens the skill's source update check. A skill installed from a commit link shows "Pinned to a specific commit, so it has no updates" instead.

### Suggest an improvement

- **Checking approved edits after a source update.** When Kinana checks approved edits again after a source update, it reads the `SKILL.md` built from the new source only. The approved description no longer counts as text of the skill, so a word that the new source removed no longer passes.
- **Lengthening marks inside a word.** A modifier letter inside a word passes only when its own writing system is the same as the letters around it. The Arabic tatweel `ـ` and the Japanese `ー` still pass. Marks that look like punctuation are now refused between Latin letters: `ˈ`, `ˑ` and `ː`. So `evilˑcom` and `httpsːˊˊevilˑcom` are refused.

### Security check

- **dynamic_context counts a placeholder in two cases only:**
  - `!`, then optional placeholders, then a backtick, as in `` !$1`id` ``;
  - a ```` ``` ```` fence at the start of a line, then optional placeholders, then `!`.

  `` `$1! `` and ```` ``$1! ```` are no longer flagged. The rules version is now 8. Kinana 0.8, 0.9 and 0.10 can read audits stored with version 8.

## Other changes

- **A download that outlives Kinana is stopped.** If Kinana stops during a GitHub download, for example after Ctrl-C or a crash, the download stops too and its temporary folder is removed.
- **Git runs with a private, empty home folder** when it fetches a skill. Your `.netrc` and Git settings are not read.

## Install

Open `Kinana-0.11.0-beta-arm64.dmg` and drag **Kinana.app** to **Applications**. Launch it from there. On first launch, macOS may ask you to confirm opening an app downloaded from the internet.

## Verify

Keep the disk image, `SHA256.txt` and `THIRD_PARTY_NOTICES.md` in the same folder. Run `shasum -a 256 -c SHA256.txt` to check the disk image and the notices. The app and the disk image are signed with a Developer ID and notarized.

## Known issues

### Install from a GitHub link (new in 0.11)

- **A skill installed from a commit link never shows an update in the app.** Links to one commit (`tree/<commit>`, and GitHub's "Copy permalink" form) are saved as pinned to that commit, so a source update check always finds the skill unchanged. Only the CLI (`kinana update <id> --ref <ref>`) can change what the skill follows.
- **The limits count the whole repository**, even for a link to one folder. A small skill in a very large repository is refused.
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
- **Older versions with a vault from 0.11:**
  - 0.8 and 0.9 do not know dynamic_context. Their `refresh-audit` offers to lower a skill it flags from **risky** to **clean**.
  - 0.10 uses the rules of version 7. Its `refresh-audit` offers to raise a skill with `` `$1! `` back to **risky**.

  If you accept in an older version, 0.11 checks the skill again.
- **Suggest an improvement was tested with a live model on three synthetic skills only**, in 0.9 and again in 0.10. The size estimate is preliminary. It is calibrated on the three calls of 0.9, which did not include the list of file names that 0.10 sends.
- 0.7 and 0.8 ignore approved improvements. If either rebuilds the vault, the skill is built without the edit until 0.9 or later builds it again.
- A vault on a network disk is not supported.
- On a network disk, a lost connection in the middle of a write was simulated, not tested on a real disk.
- The skill health line for Claude Code is experimental, and its live acceptance test has not run yet.
- If Claude replies that an input is too long, Kinana can show it as a used-up usage limit, which stops the batch. A fix needs real Claude Code error messages.
- The quote check reads only the copied sentence. A restriction or a condition in another sentence of the skill, for example "Only when the user asks." just above it, does not stop the automatic approval and gives no hint. This is one reason automatic approval is off by default. Use the **Approved automatically, not reviewed** filter if you turn it on.
- Windows is not part of this release. Kinana 0.11 is for Apple Silicon Macs only.
