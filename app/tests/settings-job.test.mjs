import {test} from 'node:test';
import assert from 'node:assert/strict';
import {followSettingsJob} from '../src/lib/settings-job.ts';

// Owner's note X4 (0.7): if the save dialog goes away during the save, its
// polling stopped and the outcome was lost: the screens were not refreshed
// after a vault switch, and a failure was never shown.
function job(statuses) {
  const calls = [];
  return {
    calls,
    api: {
      status: async () => { calls.push('status'); return statuses.shift(); },
      cancel: async () => { calls.push('cancel'); return true; },
    },
  };
}
const running = {done: false, committed: false, committing: true, error: null};

test('a save whose dialog went away is still followed to its outcome', async () => {
  const saved = {done: true, committed: true, committing: false, error: null};
  const {api, calls} = job([running, running, saved]);
  let open = true;
  const result = await followSettingsJob(api, {attached: () => open, wait: async () => { open = false; }});
  assert.deepEqual(result, {status: saved, attached: false});
  assert.deepEqual(calls, ['status', 'status', 'status', 'cancel'], 'the finished job is cleared once');
});

test('a failure after the dialog went away is returned, not dropped', async () => {
  const failed = {done: true, committed: false, committing: false, error: {code: 'IO_ERROR', reason_code: 'IO_ERROR', message: 'x'}};
  const {api} = job([running, failed]);
  let open = true;
  const result = await followSettingsJob(api, {attached: () => open, wait: async () => { open = false; }});
  assert.equal(result?.attached, false);
  assert.equal(result?.status.error?.code, 'IO_ERROR');
});

test('an open dialog gets the outcome itself', async () => {
  const saved = {done: true, committed: false, committing: false, error: null};
  const {api} = job([running, saved]);
  const result = await followSettingsJob(api, {attached: () => true, wait: async () => {}});
  assert.deepEqual(result, {status: saved, attached: true});
});
