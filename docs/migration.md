# Migration from Skills Box to Kinana

The new name is `Kinana`, and the command is `kinana`; the `skillsbox` binary bundled with the compatibility release runs the same code. The repository is [khaled1174/kinana](https://github.com/khaled1174/kinana), and the bundle id is `io.github.khaled1174.kinana`. No domain access is required to run it.

## Preview, then confirm

Close the app and any old Skills Box instance before proceeding. The old version predating the compatibility release does not understand the new writer lock; do not run it after migration. Reading from the old state or lock is allowed without writing; mutating commands return `MIGRATION_REQUIRED` until you confirm migration.

```sh
kinana migrate --dry-run --json
# Add --project for each old project missing from the registry, using the same arguments in both commands:
kinana migrate --project /path/to/project --dry-run --json
kinana migrate --project /path/to/project --confirm PREVIEW_TOKEN --json
```

Copy `preview_token` from the output after reviewing the files, locks, router, and warnings. The fingerprint is bound to the state, identity, and contents; a change or incorrect token is rejected without writing. `migrate` without confirmation displays the plan and exits with code2 if a change is needed; `--dry-run` exits with code0 for a successful preview. Do not use sudo. Reopen the app after migration succeeds.

- Only projects from `projects.toml` and explicit arguments are used; there is no home-directory scan. A project missing from the registry is skipped; it is not created. Existing locks and the absence of a lock are reported in the preview without writing.
- The entire `~/.skillsbox` directory is copied to `~/.kinana`, and the old directory remains unchanged. State files, unknown extensions, and permissions are preserved. The new SQLite index is created with the backup API from a private copy that includes WAL; the original database is not opened for writing, and no commit in WAL is lost.
- `.skillsbox.lock` is moved to `.kinana.lock` with the same bytes, permissions, and identity. The vault, `skills/`, `meta/`, and `dist/` are not moved, and link/copy/manual targets, Git history, and remotes are not changed. Future fields in lock, registry, and settings updates are preserved and do not affect path validity.
- The old owned router in `~/.claude/skills/skillsbox` and `~/.agents/skills/skillsbox` is preserved in the journal; `kinana` is published to those same two destinations after both are fully inspected. Foreign or modified content is preserved as a conflict. Migration does not install a missing skill that was not present originally. Start a new agent session or run `/reload-skills` in Claude.
- The new default vault, `~/KinanaVault`, applies only to a new account. A valid vault at `~/SkillsBox` or `~/Documents/Kinana`, or one selected in `desktop.toml` or with `--vault`, remains as is. An explicit `--vault` takes precedence over the persistent selection.

## Recovery and rollback

```sh
kinana migrate --rollback --dry-run --json
kinana migrate --rollback --confirm ROLLBACK_PREVIEW_TOKEN --json
```

Rollback applies only to the latest migration. It restores the original lock and router names and identities, and retains **the entire new state** under `journal/rolled-back-state` and the new router under `router-rolled-back-N`; it does not delete newer data. The old copy and recovery copies remain. You can preview and confirm migration again after rollback.

Exact paths appear in `journal` and `control_paths`. Control files outside projects include `~/.kinana-write.lock` for the writer lock, `~/.kinana-migrations/` for recovery records, and `~/.kinana-migration-head` for the latest operation. An interruption leaves `~/.kinana-migrating.json` and blocks writes until an explicit rollback. Persistent files outside a project do not affect its tree comparison after `unuse`.

If a lock or owned target changes after migration, or another program replaces it even with identical bytes, rollback stops, preserves the files, and reports the recovery path. Unknown content is not deleted, and conflicting states are never resolved by automatically choosing one. Ordinary updates after migration may make direct rollback impossible; consult the preserved copies instead of forcing replacement. If the old version writes to `~/.skillsbox` after migration, `MIGRATION_SOURCE_CHANGED` is reported and automatic selection stops; close it and review both copies. Do not delete the journal or ownership files to bypass the error.

Symbolic links and special files are not followed in the state tree or migration paths. Readable control/lock files and recovery records have an 8MiB limit; oversized ones produce `MIGRATION_RECORD_TOO_LARGE` instead of being truncated. Ordinary state files are copied and hashed as streams. An unreadable old source, database of unknown ownership, foreign new state, or presence of both locks is rejected before publication. These cases are not repaired automatically.

## Compatibility with the old branding

`.skillsbox-build.toml`, `.skillsbox-manual.toml`, and `.skillsbox-router.toml`, the folder hash salt, SQLite application_id, and Git guard signature remain fixed; changing them cosmetically would invalidate ownership proof or make current copies appear modified. Legacy preparation and recovery prefixes remain compatible. Historical evidence, imported skill names, and their files are not re-edited.

Migration does not change macOS or Keychain preferences or privacy permissions for the old app name, and does not delete them. The current UI saves the vault selection in the state file and does not store language or window position as persistent product preferences. Because the bundle id is new, macOS may request permissions for the newly signed app; signed-package upgrade testing remains in phase 7 and is not claimed by an unsigned local build.

Rehearsal and test report. To revert the code rename, use `git revert` on the documented commits in reverse order without rewriting history; review data rollback first if the state has been migrated.

## Version 2 index in a separate file (classification dimensions, 8.3)

This is separate from the rename migration above and does not require `kinana migrate`. The index is a cache built from vault files. Its schema version became 2 by adding one column, `when_to_use`, to the `skills` and `skills_fts` tables to support “when to use” search. This version is written to its own file: `~/.kinana/index-v2.db`.

**Beta 0.1.0's index is untouched.** Its version 1 `~/.kinana/index.db` remains in place byte for byte: no in-place migration, writing, replacement, or deletion. Beta 0.1.0 continues to work with the same vault and app state, and both versions can run on one machine.

**What happens automatically:** You do not need to do anything after updating. The first mutating command (such as `use`, `add`, or `scan`, or opening the desktop app) finds `index.db` but not `index-v2.db`, then builds a version 2 index for your vault from its files and the project lock files in its registry, as `kinana doctor --rebuild-index` does. Nothing is transferred from the old index contents, nothing is written inside the vault, and no Git activity occurs. The update itself changes nothing in `box.toml`, `meta/`, or projects.

**What you may see after updating:**

| Situation | Result | Resolution |
| --- | --- | --- |
| First `kinana search`, `list`, `show`, or `doctor` after updating | Usual results, from an in-memory version; nothing is written (0.7) | None |
| Open the UI or run the first mutating command after updating | Usual results; `index-v2.db` appears next to `index.db` | None |
| The first command after updating was a preview that needs the index (`--dry-run`, or `update` or `refresh-audit` before confirmation) | `INDEX_MISSING`: the preview writes nothing, including the index | `kinana doctor --rebuild-index`, or any mutating command, then retry the preview |
| Another vault shared the old index | Its rows are built when the first command writes to it | None |
| Search with this version after beta changed the vault, or with beta after this version changed it | `INDEX_STALE`: each version updates its own index | `kinana doctor --rebuild-index` with the version that reported the error, or any command that changes the vault using that version |
| `kinana doctor` in either version after the other activated a skill in a project | Project-index check fails until it is updated | `kinana doctor --rebuild-index` with that version |
| Search while state is still in `~/.skillsbox`, before `kinana migrate` | Results use name, description, role, and tags, without “when to use”, and with no writes | Run `kinana migrate` as described above; afterward `index-v2.db` is built as in the first row |

`list`, `show`, and `status` read from vault and project files, so they are unaffected by either stale index.

**Running both versions on one vault:** Tested with the actual beta executable (`the_beta_and_this_version_both_work_on_one_vault`). Beta ignores fields it does not know and preserves them when rewriting a file, because it writes only its own keys:

- The `stacks` and `stages` lists in `box.toml`.
- `stack` and `stage` under `[classification]`, including after `pin` or `category` with beta.
- The `[proposal_dimensions]` table in a meta file, containing `stack` and `stage` for the pending agent proposal. These are stored there rather than inside `[proposal]`, because beta rejects any unknown key inside `[proposal]` and then cannot read the whole vault.

What to know when switching between versions:

- Beta does not display or filter by dimensions, and does not search “when to use”.
- If you accept or reject a proposal written by this version in beta, beta deletes `[proposal]` but leaves the `[proposal_dimensions]` table in the file without a proposal, and does not touch `stack` and `stage` under `[classification]`. This version ignores the remaining table and deletes it on the next write to that file. If you reclassify with beta before that, this version will read the new proposal along with the old two values; review them before accepting or reject the proposal.
- Rollback, deletion, and other commands create ordinary commits in the vault that both versions can read.
- **The router is not shared between versions.** After `init --install-router` in this version, the installed router contains new text that asks for `kinana list --brief`, a command beta does not know (`INVALID_ARGUMENTS`); beta's `init --install-router` then returns `ROUTER_CONFLICT` because it does not know the new text, and changes nothing. The agent loading the router needs this version of `kinana` in PATH.
- If several commands start together on the first run after updating, each waits up to three seconds for the index build; if it cannot be built, a warning explaining why is printed to stderr and the command continues.

**Returning to beta 0.1.0:** Nothing is required. Its `index.db` was not changed; if this version changed the vault since beta was last used, run `doctor --rebuild-index` with beta once for each vault. Beta does not read `index-v2.db`, which does not affect it; you can delete that file if you no longer use this version.

**Limits:** A file at `index-v2.db` that lacks a Kinana identifier, has a version other than 1 or 2, or whose tables do not match its version's layout is not built over or replaced (`INDEX_CONFLICT`). If it has a version 2 header, `doctor --rebuild-index` treats it as a corrupt owned index: it rebuilds the selected vault scope and saves the original as a backup whose path it reports. This version never writes a version 1 file at any index path, including with `doctor --rebuild-index`. If a process is killed while writing the index and leaves `index-v2.db-journal`, commands stop with `INDEX_BUSY` and do not delete the sidecar; because the index is a cache, move `index-v2.db` and its sidecar together, then run `doctor --rebuild-index` for each vault.
