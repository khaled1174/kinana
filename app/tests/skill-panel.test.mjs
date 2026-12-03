import {test} from 'node:test';
import assert from 'node:assert/strict';
import {detailPane, retriesDetail} from '../src/lib/skill-panel.ts';

test('a failed detail read shows its error instead of loading forever', () => {
  assert.equal(detailPane(null, undefined, null), 'empty');
  assert.equal(detailPane('a', undefined, null), 'loading');
  assert.equal(detailPane('a', {skill: 'a'}, null), 'detail');
  assert.equal(detailPane('a', undefined, 'a'), 'error');
  // The failure of another skill does not stop this one from loading.
  assert.equal(detailPane('b', undefined, 'a'), 'loading');
});

test('choosing the skill whose read failed reads it again; other clicks do not', () => {
  assert.equal(retriesDetail('a', 'a', 'a'), true);
  assert.equal(retriesDetail('a', 'a', null), false);
  assert.equal(retriesDetail('a', 'b', 'a'), false);
  assert.equal(retriesDetail(null, 'a', null), false);
});
