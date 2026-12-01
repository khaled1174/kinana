import {test} from 'node:test';
import assert from 'node:assert/strict';
import {categoryCounts, categoryOptions, toggleCategory, withCategories, filtersActive, emptyListState} from '../src/lib/vault-filter.ts';

const none = {query: '', category: null, audit: null, agent: null, state: null, pinned: false};
const item = (id, category, extra = {}) => ({skill: {id, category, ...extra}, state: 'original', classified_by: 'agent'});
const vault = [item('a', 'design-ui'), item('b', 'security'), item('c', 'design-ui'), item('d', 'testing'), item('e', 'legacy-cat')];

test('each category shows its number of skills, configured ones first and unknown ones after by name', () => {
  const counts = categoryCounts(vault);
  assert.equal(counts.get('design-ui'), 2);
  assert.deepEqual(categoryOptions(['security', 'design-ui', 'docs'], counts), [
    {name: 'security', count: 1}, {name: 'design-ui', count: 2}, {name: 'docs', count: 0},
    {name: 'legacy-cat', count: 1}, {name: 'testing', count: 1},
  ]);
});

test('opening one category lists its skills in the same list', () => {
  assert.deepEqual(withCategories(vault, ['design-ui']).map(i => i.skill.id), ['a', 'c']);
});

test('two chosen categories show the union of their skills, in list order', () => {
  const chosen = toggleCategory(toggleCategory([], 'security'), 'design-ui');
  assert.deepEqual(chosen, ['security', 'design-ui']);
  assert.deepEqual(withCategories(vault, chosen).map(i => i.skill.id), ['a', 'b', 'c']);
  assert.deepEqual(toggleCategory(chosen, 'security'), ['design-ui']);
});

test('no chosen category keeps every item and the same array', () => {
  assert.equal(withCategories(vault, []), vault);
});

test('the union applies on top of the agent, audit and state filters the core already applied', () => {
  // The core returned only the skills that pass `agent: codex, audit: clean, state: approved`.
  const fromCore = [item('a', 'design-ui'), item('d', 'testing')];
  assert.deepEqual(withCategories(fromCore, ['design-ui', 'security']).map(i => i.skill.id), ['a']);
  assert.equal(filtersActive({...none, agent: 'codex'}, '', []), true);
  assert.equal(filtersActive({...none, audit: 'clean'}, '', []), true);
  assert.equal(filtersActive({...none, state: 'approved'}, '', []), true);
});

test('an empty result names the chosen categories and offers to remove the filters', () => {
  const chosen = ['security', 'docs'];
  assert.deepEqual(withCategories([item('a', 'design-ui')], chosen), []);
  assert.deepEqual(emptyListState(5, none, '', chosen), {kind: 'no-results', categories: chosen, clearable: true});
  assert.deepEqual(emptyListState(5, {...none, query: 'zz'}, 'zz', []), {kind: 'no-results', categories: [], clearable: true});
  assert.deepEqual(emptyListState(5, none, '', []), {kind: 'no-results', categories: [], clearable: false});
  assert.deepEqual(emptyListState(0, none, '', chosen), {kind: 'empty-vault'});
});
