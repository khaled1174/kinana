// The live release check starts its .e2e positive control only inside the
// .e2e app's temporary identity (0.8 backlog, owner 2026-12-03: on 2026-12-03
// the run left 7 .e2e paths in ~/Library and /private/var/folders). No app is
// started here: a stand-in helper records the steps.
import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { withE2EIdentity } from './support/e2e-identity.mjs';

const here = path.dirname(fileURLToPath(import.meta.url));

function fixture(t, endReport = { clean: true }, beginStatus = 0) {
  const dir = mkdtempSync(path.join(tmpdir(), 'kinana-identity-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const log = path.join(dir, 'steps.log');
  const helper = path.join(dir, 'helper.mjs');
  writeFileSync(helper, `import { appendFileSync } from 'node:fs';
const [log, step, flag, session] = process.argv.slice(2);
appendFileSync(log, step + ' ' + flag + ' ' + session + '\\n');
if (step === 'begin' && ${beginStatus}) { console.error('Pre-existing .e2e data'); process.exit(${beginStatus}); }
console.log(JSON.stringify(step === 'end' ? ${JSON.stringify(endReport)} : { identity: 'x.e2e' }));
`);
  const session = path.join(dir, 'session');
  const steps = () => readFileSync(log, 'utf8').trim().split('\n').map(line => line.split(' ')[0]);
  return { command: [process.execPath, helper, log], session, steps, log };
}

test('the .e2e run happens between begin and end, with its TMPDIR in the session', async t => {
  const f = fixture(t);
  let seen;
  const { value, identity } = await withE2EIdentity(f, env => {
    seen = { steps: f.steps(), env };
    return 'ran';
  });
  assert.equal(value, 'ran');
  assert.deepEqual(seen.steps, ['begin']);
  assert.equal(seen.env.TMPDIR, `${path.join(f.session, 'tmp')}/`);
  assert.deepEqual(f.steps(), ['begin', 'end']);
  assert.match(readFileSync(f.log, 'utf8'), new RegExp(`end --session ${f.session}`));
  assert.equal(identity.clean, true);
});

test('end still runs when the .e2e run fails, and the run failure is reported', async t => {
  const f = fixture(t);
  await assert.rejects(withE2EIdentity(f, async () => { throw new Error('e2e exited'); }), /e2e exited/);
  assert.deepEqual(f.steps(), ['begin', 'end']);
});

test('a refused begin starts nothing', async t => {
  const f = fixture(t, { clean: true }, 2);
  let started = false;
  await assert.rejects(withE2EIdentity(f, () => { started = true; }), /begin failed \(2\).*Pre-existing/s);
  assert.equal(started, false);
  assert.deepEqual(f.steps(), ['begin']);
});

test('.e2e paths left after end fail the check by name', async t => {
  const f = fixture(t, { clean: false, library_e2e_remaining: ['/u/Library/WebKit/x.e2e'], darwin_e2e_remaining: [], darwin_e2e_cleanup: [] });
  await assert.rejects(withE2EIdentity(f, () => 'ran'), /\.e2e paths left after the run: .*Library\/WebKit\/x\.e2e/);
});

test('release-isolation.mjs starts the .e2e control only inside the identity', () => {
  const source = readFileSync(path.join(here, 'release-isolation.mjs'), 'utf8');
  const starts = [...source.matchAll(/checkRuntime\('e2e'/g)];
  assert.equal(starts.length, 1, 'one start of the .e2e control');
  const wrapped = source.match(/withE2EIdentity\(\s*\{[^]*?\},\s*env\s*=>\s*checkRuntime\('e2e',\s*env\)/);
  assert.ok(wrapped, 'the .e2e start is the body of withE2EIdentity');
  assert.match(source, /scripts\/e2e-identity\.py|'scripts', 'e2e-identity\.py'/);
});
