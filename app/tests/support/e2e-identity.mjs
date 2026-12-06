import { spawnSync } from 'node:child_process';
import path from 'node:path';

// Runs `run(env)` inside the .e2e app's temporary identity
// (scripts/e2e-identity.py, the rules of scripts/run-isolated-ui.py).
// `begin` refuses when the .e2e app's ~/Library data exists and records the
// .e2e folders already under the per-user Darwin roots; `end` runs even when
// `run` fails, moves the ~/Library paths into the session folder and removes
// only the Darwin folders created since `begin` (0.8 backlog, owner
// 2026-12-03). `command` is the helper's command line without the step.
export async function withE2EIdentity({ command, session }, run) {
  const step = name => {
    const [program, ...args] = command;
    const result = spawnSync(program, [...args, name, '--session', session], { encoding: 'utf8' });
    if (result.error) throw result.error;
    if (result.status !== 0) throw new Error(`.e2e identity ${name} failed (${result.status}): ${result.stderr}${result.stdout}`);
    return JSON.parse(result.stdout);
  };
  step('begin');
  let value;
  let failure;
  try {
    value = await run({ TMPDIR: `${path.join(session, 'tmp')}/` });
  } catch (error) {
    failure = error;
  }
  const identity = step('end');
  if (failure) throw failure;
  if (!identity.clean) {
    throw new Error(`.e2e paths left after the run: ${JSON.stringify({
      library: identity.library_e2e_remaining, darwin: identity.darwin_e2e_remaining,
      cleanup: identity.darwin_e2e_cleanup })}`);
  }
  return { value, identity };
}
