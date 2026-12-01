import {test} from 'node:test';
import assert from 'node:assert/strict';
import {withQuery} from '../src/lib/vault-filter.ts';

test('the search pause keeps the same filter when its text has not changed, so the catalog is not reloaded', () => {
  const filter = {query: '', state: 'all'};
  assert.equal(withQuery(filter, ''), filter);
  const next = withQuery(filter, 'تصميم');
  assert.notEqual(next, filter);
  assert.deepEqual(next, {query: 'تصميم', state: 'all'});
  assert.equal(withQuery(next, 'تصميم'), next);
});
