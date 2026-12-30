import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {answeredByFacts, withFacts, STATE_FILTERS} from '../src/lib/vault-filter.ts';

const none = {query: '', category: null, audit: null, agent: null, state: null, pinned: false};
// Written by crates/core/tests/catalog_filters.rs from the core's own answers.
const core = JSON.parse(readFileSync(new URL('../../tests/fixtures/catalog-filters.json', import.meta.url), 'utf8'));

test('favorites, audit and state list what the core lists, in its order, for every combination', () => {
  assert.equal(core.cases.length, 2 * 5 * 5);
  for (const {ids, ...facts} of core.cases) {
    const filter = {...none, ...facts};
    assert.equal(answeredByFacts(filter), true);
    assert.deepEqual(withFacts(core.items, filter).map(item => item.skill.id), ids, JSON.stringify(filter));
  }
  // Every state the screen offers is compared above or left to the core.
  const compared = new Set(core.cases.map(({state}) => state));
  assert.deepEqual(STATE_FILTERS.filter(state => !compared.has(state)), ['auto_unreviewed']);
});

test('a search, an agent, a category and automatic approvals are left to the core', () => {
  for (const part of [{query: 'x'}, {query: ' '}, {agent: 'codex'}, {category: 'other'}, {state: 'auto_unreviewed'}])
    assert.equal(answeredByFacts({...none, pinned: true, ...part}), false, JSON.stringify(part));
});
