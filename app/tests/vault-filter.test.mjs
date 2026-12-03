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

test('after a failed read for a new search, the earlier rows are not listed under it', async () => {
  const {listedItems} = await import('../src/lib/vault-filter.ts');
  const rows = [{skill: {id: 'old-match', category: 'other'}}];
  const first = {query: 'old', state: null}, second = {query: 'new', state: null};
  // The read for `first` succeeded: its rows are listed.
  assert.equal(listedItems(rows, first, first, false), rows);
  // A read for `second` is running: the earlier rows stay, disabled by the screen.
  assert.equal(listedItems(rows, first, second, true), rows);
  // The read for `second` failed: nothing from `first` is listed under it.
  assert.deepEqual(listedItems(rows, first, second, false), []);
  // A failed reload of the same filter still lists the rows read for it.
  assert.equal(listedItems(rows, second, second, false), rows);
});
