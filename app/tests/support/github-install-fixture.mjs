import {chmodSync, mkdirSync, mkdtempSync, writeFileSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import path from 'node:path';
import {syntheticSkill} from './synthetic-skill.mjs';

// 0.11 (owner, 2026-12-09): «.e2e: مواصفة جديدة للنافذة بمصدر محلي اصطناعي».
// The synthetic GitHub source of github-install.e2e.mjs, built the way
// crates/core/tests/github_source.rs builds its own: local Git repositories
// reached through a fake `git` placed first on the app's PATH. The fake git
// only rewrites three github.com URLs, all under the owner name
// `e2e-fixture`; every other call goes to /usr/bin/git unchanged. Nothing
// here reaches the network.
//
// wdio.conf.mjs puts the fake git on the app's PATH only when the runner was
// started with `--spec github-install` (KINANA_ISOLATED_SPEC), so no other
// spec sees it.
export const GITHUB_INSTALL_SPEC = 'github-install';

const OWNER = 'https://github.com/e2e-fixture';
export const GITHUB_URLS = {
  // One synthetic skill: the preview, install and after-install view.
  skills: `${OWNER}/skills`,
  // One synthetic skill whose folder holds a Git LFS pointer file.
  lfs: `${OWNER}/lfs-skills`,
  // Never cloned: the fake git records its PID and sleeps, for cancel.
  slow: `${OWNER}/slow-skills`,
};
export const SKILL_ID = 'github-install-probe';
export const LFS_SKILL_ID = 'github-lfs-probe';
// The same pointer text as the core test (github_source.rs, item 6).
const LFS_POINTER = 'version https://git-lfs.github.com/spec/v1\noid sha256:4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393\nsize 12345\n';

function git(repo, args) {
  const env = {...process.env, GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: '/dev/null', GIT_TERMINAL_PROMPT: '0'};
  for (const key of Object.keys(env)) if (key.startsWith('GIT_') && !['GIT_CONFIG_NOSYSTEM', 'GIT_CONFIG_GLOBAL', 'GIT_TERMINAL_PROMPT'].includes(key)) delete env[key];
  const result = spawnSync('/usr/bin/git', ['-C', repo, '-c', 'core.hooksPath=/dev/null',
    '-c', 'user.name=GitHub Install Fixture', '-c', 'user.email=github-install@test.invalid', ...args],
  {env, encoding: 'utf8'});
  if (result.status !== 0) throw new Error(`git ${args.join(' ')}: ${result.stdout}${result.stderr}`);
  return result.stdout.trim();
}

function repository(repo, files) {
  mkdirSync(repo, {recursive: true});
  git(repo, ['init', '--quiet', '--template=', '-b', 'main']);
  files(repo);
  git(repo, ['add', '--all']);
  git(repo, ['commit', '--quiet', '-m', 'Synthetic GitHub install fixture']);
  return git(repo, ['rev-parse', 'HEAD']);
}

// The fake git. Each call is logged as one line, `<pid>\t<arg>\t<arg>...`,
// before anything else, so the spec sees every call the app made. For the
// first clone or fetch it rewrites the fixture URL to the local repository
// and allows the file protocol for that one operation (the core passes
// protocol.file.allow=never before it; the later -c wins). The slow URL never
// reaches git: the call records its PID and sleeps until the app stops it.
function wrapper(root, repos) {
  return `#!/bin/sh
# github-install.e2e.mjs fake git (app/tests/support/github-install-fixture.mjs)
# Whatever a redirect below misses fails here: real git may open no network.
export GIT_ALLOW_PROTOCOL=file
root='${root}'
{ printf '%s' "$$"; for argument do printf '\\t%s' "$argument"; done; printf '\\n'; } >> "$root/calls.log"
operation=
slow=
count=$#
for argument do
  case "$argument" in
    '${GITHUB_URLS.skills}.git') argument='file://${repos.skills}' ;;
    '${GITHUB_URLS.lfs}.git') argument='file://${repos.lfs}' ;;
    '${GITHUB_URLS.slow}.git') slow=1 ;;
  esac
  if [ -z "$operation" ] && { [ "$argument" = clone ] || [ "$argument" = fetch ]; }; then
    operation=$argument
    set -- "$@" -c protocol.file.allow=always "$argument"
  else
    set -- "$@" "$argument"
  fi
done
shift "$count"
if [ -n "$slow" ]; then
  echo $$ > "$root/slow.pid.tmp"
  mv "$root/slow.pid.tmp" "$root/slow.pid"
  exec /bin/sleep 90
fi
exec /usr/bin/git "$@"
`;
}

export function prepareGithubInstallFixture(base) {
  const root = mkdtempSync(path.join(base, 'github-install-'));
  if (/['\s]/.test(root)) throw new Error(`Unexpected fixture path: ${root}`);
  const bin = path.join(root, 'bin');
  mkdirSync(bin);
  const repos = {skills: path.join(root, 'skills'), lfs: path.join(root, 'lfs-skills')};
  const commits = {
    skills: repository(repos.skills, repo => {
      syntheticSkill(path.join(repo, 'skills', SKILL_ID), SKILL_ID,
        'Synthetic skill installed from a GitHub link in the e2e test.');
      writeFileSync(path.join(repo, 'skills', SKILL_ID, 'reference.txt'), 'Synthetic reference.\n');
    }),
    lfs: repository(repos.lfs, repo => {
      writeFileSync(path.join(repo, '.gitattributes'), '*.bin filter=lfs diff=lfs merge=lfs -text\n');
      syntheticSkill(path.join(repo, 'skills', LFS_SKILL_ID), LFS_SKILL_ID,
        'Synthetic skill whose model file is a Git LFS pointer.');
      writeFileSync(path.join(repo, 'skills', LFS_SKILL_ID, 'model.bin'), LFS_POINTER);
    }),
  };
  const fake = path.join(bin, 'git');
  writeFileSync(fake, wrapper(root, repos));
  chmodSync(fake, 0o700);
  writeFileSync(path.join(root, 'calls.log'), '');
  const fixture = {root, bin, repos, commits, urls: GITHUB_URLS, calls: path.join(root, 'calls.log'),
    slowPid: path.join(root, 'slow.pid'), skill: SKILL_ID, lfsSkill: LFS_SKILL_ID};
  writeFileSync(path.join(root, 'fixture.json'), JSON.stringify(fixture, null, 2) + '\n');
  return fixture;
}
