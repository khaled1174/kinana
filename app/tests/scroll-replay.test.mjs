import assert from 'node:assert/strict';
import test from 'node:test';
import {replayScroll} from './support/scroll-replay.mjs';

// A synthetic page: a scroll container whose content above the target has a
// height that depends on the font, as with the 0.4 and shared builds.
function page({above, viewport = 600, targetHeight = 20, live = true}) {
  const state = {scrollTop: 0, above, live};
  const centre = () => { state.scrollTop = Math.max(0, state.above + targetHeight / 2 - viewport / 2); };
  const io = {
    calls: [],
    scroll: async (element, options) => {
      io.calls.push(['scroll', element, options]);
      if (element === 'label' && !state.live) return false;
      if (element === null) return false;
      if (options?.block === 'center') centre();
      return true;
    },
    find: async selector => { io.calls.push(['find', selector]); return selector === 'label:has(x)' ? 'label-again' : null; },
  };
  // Where the target sits on screen: the same in every view when centred.
  const targetY = () => state.above - state.scrollTop;
  return {state, io, centre, targetY};
}

test('without a remembered scroll nothing is done', async () => {
  const {io} = page({above: 900});
  assert.equal(await replayScroll(undefined, io), 'none');
  assert.deepEqual(io.calls, []);
});

test('the r6 case: carried pixels shift the view; replaying the scroll puts the target at the same place in every build', async () => {
  // The spec centres the label once with one font, then the view changes font.
  const shared = page({above: 900});
  shared.centre();
  const carried = shared.state.scrollTop;
  const older = page({above: 932});           // 32 px more above the label
  older.state.scrollTop = carried;            // old behaviour: pixels carried over
  assert.equal(older.targetY() - shared.targetY(), 32);
  const target = {element: 'label', selector: 'label:has(x)', options: {block: 'center'}};
  assert.equal(await replayScroll(target, older.io), 'replayed');
  assert.equal(older.targetY(), shared.targetY());
  assert.deepEqual(older.io.calls, [['scroll', 'label', {block: 'center'}]]);
});

test('a stale element after a language switch is found again by its selector', async () => {
  const {io} = page({above: 900, live: false});
  const target = {element: 'label', selector: 'label:has(x)', options: {block: 'center'}};
  assert.equal(await replayScroll(target, io), 'replayed-by-selector');
  assert.deepEqual(io.calls.map(call => call[0]), ['scroll', 'find', 'scroll']);
  assert.equal(io.calls[2][1], 'label-again');
});

test('a target that is gone is reported and leaves the scroll alone', async () => {
  const {io, state} = page({above: 900, live: false});
  state.scrollTop = 123;
  const target = {element: 'label', selector: 'missing', options: {block: 'center'}};
  assert.equal(await replayScroll(target, io), 'not-shown');
  assert.equal(state.scrollTop, 123);
});
