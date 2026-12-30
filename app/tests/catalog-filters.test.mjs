import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {answerFor, askedOfCore, catalogRequests, takeRead, withFacts} from '../src/lib/catalog-reads.ts';

const none = {query: '', category: null, audit: null, agent: null, state: null, pinned: false};
const catalog = (items = [], warnings = []) => ({vault: '/v', categories: [], stacks: [], stages: [], total: items.length, items, warnings});
const ids = items => items.map(item => item.skill.id);
// Written by crates/core/tests/catalog_filters.rs from the core's own answers.
const shared = JSON.parse(readFileSync(new URL('../../tests/fixtures/catalog-filters.json', import.meta.url), 'utf8'));

test('favorites, audit and state list the skills the core lists, in its order, for every combination', () => {
  let compared = 0;
  for (const {query, agent, ids: found, cases} of shared.asks) {
    // What the core answers for the search and agent alone.
    const reply = shared.items.filter(item => found.includes(item.skill.id));
    assert.deepEqual(ids(reply), found);
    for (const {ids: expected, ...facts} of cases) {
      const filter = {...none, query, agent, ...facts};
      assert.deepEqual(ids(withFacts(reply, filter)), expected, JSON.stringify(filter));
      compared++;
    }
  }
  assert.equal(compared, 2 * 2 * 5 * 6);
});

test('no favorites, audit or state keeps the same array, so nothing re-renders', () => {
  assert.equal(withFacts(shared.items, {...none, query: 'x', agent: 'codex'}), shared.items);
});

test('the launch and every edit read the whole vault once, not twice', () => {
  assert.deepEqual(catalogRequests(none, 0, undefined, none), [none]);
  assert.deepEqual(catalogRequests(none, 1, 0, none), [none]);
  // Under a search the totals still need every skill, once per edit.
  const search = {...none, query: 'x'};
  assert.deepEqual(catalogRequests(search, 1, 0, none), [search, none]);
  assert.deepEqual(catalogRequests(search, 1, 1, none), [search]);
});

test('favorites, audit and state are not sent; the search and the agent are', () => {
  const whole = catalog();
  assert.deepEqual(askedOfCore({...none, pinned: true, audit: 'risky', state: 'pending'}, whole), none);
  assert.deepEqual(askedOfCore({...none, query: 'x', agent: 'codex', pinned: true, audit: 'risky'}, whole), {...none, query: 'x', agent: 'codex'});
});

test('automatic approvals are asked of the core whenever the marks may be missing', () => {
  const filter = {...none, state: 'auto_unreviewed', pinned: true};
  const asked = {...none, state: 'auto_unreviewed'};
  assert.deepEqual(askedOfCore(filter, catalog()), none);
  assert.deepEqual(askedOfCore(filter, undefined), asked);
  // The core answers this state with an error when it cannot read the history.
  assert.deepEqual(askedOfCore(filter, catalog([], ['AUTO_APPROVAL_HISTORY_UNAVAILABLE: GIT_ERROR'])), asked);
  assert.deepEqual(askedOfCore({...filter, query: 'x'}, catalog()), {...asked, query: 'x'});
});

test('replies that arrive out of order leave the newest one', () => {
  const wanted = {asked: none, revision: 0};
  const first = {catalog: catalog(), asked: none, revision: 0, order: 1}, second = {...first, catalog: catalog(), order: 2};
  assert.equal(takeRead(takeRead({}, second, wanted), first, wanted).whole, second);
  // An earlier reply is still worth showing until the newest one arrives.
  assert.equal(takeRead({}, first, wanted).whole, first);
  assert.equal(takeRead(takeRead({}, first, wanted), second, wanted).whole, second);
});

test('a reply asked before an edit or vault change is dropped, and the held one no longer answers', () => {
  const read = {catalog: catalog(), asked: none, revision: 0, order: 1};
  assert.deepEqual(takeRead({}, read, {asked: none, revision: 1}), {});
  const held = takeRead({}, read, {asked: none, revision: 0});
  assert.equal(answerFor(held, none, 0), read);
  assert.equal(answerFor(held, none, 1), undefined);
});

test('the reply for another search never answers, and the whole list stays for when it is cleared', () => {
  const old = {...none, query: 'old'}, next = {...none, query: 'new'};
  const whole = {catalog: catalog(), asked: none, revision: 0, order: 1};
  const read = {catalog: catalog(), asked: old, revision: 0, order: 2};
  const held = takeRead({whole}, read, {asked: old, revision: 0});
  assert.equal(answerFor(held, old, 0), read);
  assert.equal(answerFor(held, next, 0), undefined);
  assert.equal(answerFor(held, {...old, agent: 'codex'}, 0), undefined);
  assert.equal(answerFor(held, none, 0), whole);
  assert.equal(takeRead({whole}, read, {asked: next, revision: 0}).narrow, undefined);
});
