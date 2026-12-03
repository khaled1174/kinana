import test from 'node:test';
import assert from 'node:assert/strict';
import {traceCalls} from './support/trace-calls.mjs';

// Review 0.7, item 49: an empty trace is no call, not one.
test('an empty or blank trace counts no call; each non-blank line is one call',()=>{
  assert.equal(traceCalls(''),0);
  assert.equal(traceCalls('\n'),0);
  assert.equal(traceCalls(' \n\t\n'),0);
  assert.equal(traceCalls('{"argv":["-p"]}\n'),1);
  assert.equal(traceCalls('{"argv":["-p"]}\n\n{"argv":["-p"]}\n'),2);
});
