import assert from 'node:assert/strict';
import test from 'node:test';
import {FRAME_ATTEMPTS, takeStable} from './support/stable-frames.mjs';

// Synthetic frame sets: each string is one frame's file name.
const sets = (...rows) => {
  const calls = [];
  const take = async attempt => {
    calls.push(attempt);
    return {ready: {attempt}, frames: rows[Math.min(attempt, rows.length) - 1].map(file => ({file}))};
  };
  return {take, calls};
};

test('a view whose five frames agree is taken once', async () => {
  const {take, calls} = sets(['a', 'a', 'a', 'a', 'a']);
  const shot = await takeStable(take);
  assert.deepEqual(calls, [1]);
  assert.equal(shot.stable, true);
  assert.equal(shot.attempts, 1);
});

test('a view that changed during its frames is taken again from readiness, and the agreeing set is kept', async () => {
  // The night-run case: a reload after the readiness check, then the settled view.
  const {take, calls} = sets(['loading', 'loading', 'loaded', 'loaded', 'loaded'], ['loaded', 'loaded', 'loaded', 'loaded', 'loaded']);
  const shot = await takeStable(take);
  assert.deepEqual(calls, [1, 2]);
  assert.equal(shot.stable, true);
  assert.equal(shot.attempts, 2);
  assert.deepEqual(shot.ready, {attempt: 2});
  assert.deepEqual(new Set(shot.frames.map(frame => frame.file)), new Set(['loaded']));
});

test('a view that never agrees stops after the limit and is marked unstable', async () => {
  const {take, calls} = sets(['a', 'b', 'a', 'a', 'a']);
  const shot = await takeStable(take);
  assert.equal(calls.length, FRAME_ATTEMPTS);
  assert.equal(shot.stable, false);
  assert.equal(shot.attempts, FRAME_ATTEMPTS);
  assert.equal(shot.frames.length, 5);
});
