import {test} from 'node:test';
import assert from 'node:assert/strict';
import {followSourceJob} from '../src/lib/source-job.ts';

// 0.7 item 24 (b): when the source-update dialog asked to cancel and the
// engine refused (the update was already being saved), the dialog stopped
// following the job. The update was committed, but the vault was never
// refreshed and the dialog stayed open on the old preview.
function job(statuses, cancels) {
  const calls = [];
  return {
    calls,
    api: {
      status: async () => { calls.push('status'); return statuses.shift(); },
      cancel: async () => { const accepted = cancels.shift(); calls.push(accepted ? 'cancel' : 'cancel-refused'); return accepted; },
    },
  };
}
const fetching = {done: false, committing: false, report: null, error: null};
const committing = {done: false, committing: true, report: null, error: null};
const committed = {done: true, committing: false, report: {committed: true}, error: null};

test('a refused cancel keeps following the job to its committed outcome', async () => {
  const {api, calls} = job([fetching, committing, committing, committed], [false, true]);
  let asked = false;
  const outcome = await followSourceJob(api, {active: () => true, cancelRequested: () => asked, wait: async () => { asked = true; }});
  assert.deepEqual(outcome, {cancelled: false, status: committed, cancelRefused: true});
  assert.deepEqual(calls, ['status', 'status', 'cancel-refused', 'status', 'status', 'cancel'],
    'one cancel request, refused once, then the finished job is cleared');
});

test('an accepted cancel stops following', async () => {
  const {api, calls} = job([fetching, fetching], [true]);
  let asked = false;
  const outcome = await followSourceJob(api, {active: () => true, cancelRequested: () => asked, wait: async () => { asked = true; }});
  assert.deepEqual(outcome, {cancelled: true});
  assert.deepEqual(calls, ['status', 'status', 'cancel']);
});

test('a job that finished before the cancel was sent returns its outcome', async () => {
  const {api, calls} = job([fetching, committed], [true]);
  let asked = false;
  const outcome = await followSourceJob(api, {active: () => true, cancelRequested: () => asked, wait: async () => { asked = true; }});
  assert.deepEqual(outcome, {cancelled: false, status: committed, cancelRefused: false});
  assert.deepEqual(calls, ['status', 'status', 'cancel']);
});

test('statuses reach the dialog while it follows', async () => {
  const {api} = job([fetching, committing, committed], [true]);
  const seen = [];
  await followSourceJob(api, {active: () => true, cancelRequested: () => false, wait: async () => {}, onStatus: s => seen.push(s.committing)});
  assert.deepEqual(seen, [false, true, false]);
});

test('a dialog that went away stops following without an outcome', async () => {
  const {api, calls} = job([fetching, fetching], []);
  let open = true;
  const outcome = await followSourceJob(api, {active: () => open, cancelRequested: () => false, wait: async () => { open = false; }});
  assert.equal(outcome, null);
  assert.deepEqual(calls, ['status']);
});
