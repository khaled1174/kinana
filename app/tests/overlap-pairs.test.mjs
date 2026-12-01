import {test} from 'node:test';
import assert from 'node:assert/strict';
import {candidatePairs, pairKey, pairSummary, reasonPart, shortText, splitSkipped, SUMMARY_LIMIT} from '../src/lib/overlap-pairs.ts';

const role = 'role_similarity: 3 shared substantive tokens; Jaccard 3/4 >= 0.6';

test('a candidate of two skills is one pair with its reasons', () => {
  const pairs = candidatePairs([{skill_ids: ['api-review', 'ui-review'], category: 'testing-qa', reasons: ['agent_overlap: ui-review -> api-review (classification.overlaps_with)', role]}]);
  assert.deepEqual(pairs, [{key: 'api-review+ui-review', ids: ['api-review', 'ui-review'], category: 'testing-qa', reasons: ['agent_overlap: ui-review -> api-review (classification.overlaps_with)', role]}]);
});

test('a candidate of three skills splits into its three pairs, each with the reasons that name it', () => {
  const pairs = candidatePairs([{skill_ids: ['c', 'a', 'b'], category: null, reasons: ['agent_overlap: a -> b (classification.overlaps_with)', 'agent_overlap: c -> a (proposal.overlaps_with (legacy pending proposal))', role]}]);
  assert.deepEqual(pairs.map(p => p.key), ['a+c', 'b+c', 'a+b']);
  assert.deepEqual(pairs.find(p => p.key === 'a+b').reasons, ['agent_overlap: a -> b (classification.overlaps_with)', role]);
  assert.deepEqual(pairs.find(p => p.key === 'a+c').reasons, ['agent_overlap: c -> a (proposal.overlaps_with (legacy pending proposal))', role]);
  assert.deepEqual(pairs.find(p => p.key === 'b+c').reasons, [role], 'no reason is invented for a pair');
  for (const pair of pairs) assert.deepEqual(pair.ids, [...pair.ids].sort());
});

test('the same pair from two candidates is shown once with both reasons', () => {
  const pairs = candidatePairs([
    {skill_ids: ['a', 'b'], category: 'x', reasons: [role]},
    {skill_ids: ['b', 'a'], category: 'y', reasons: [role, 'agent_overlap: b -> a (classification.overlaps_with)']},
  ]);
  assert.equal(pairs.length, 1);
  assert.deepEqual(pairs[0].reasons, [role, 'agent_overlap: b -> a (classification.overlaps_with)']);
  assert.equal(pairs[0].category, null);
});

test('reasons are read by their existing code, and anything else stays as it is', () => {
  assert.deepEqual(reasonPart('agent_overlap: a -> b (classification.overlaps_with)'), {code: 'agent_overlap', from: 'a', to: 'b', legacy: false});
  assert.deepEqual(reasonPart('agent_overlap: a -> b (proposal.overlaps_with (legacy pending proposal))'), {code: 'agent_overlap', from: 'a', to: 'b', legacy: true});
  assert.deepEqual(reasonPart(role), {code: 'role_similarity', shared: 3, union: 4});
  assert.deepEqual(reasonPart('something new'), {code: null, raw: 'something new'});
});

test('the short description stops at 140 characters, counting code points', () => {
  assert.equal(SUMMARY_LIMIT, 140);
  const exact = 'x'.repeat(140);
  assert.equal(shortText(exact), exact);
  const long = 'ك'.repeat(139) + ' تكملة';
  const cut = shortText(long);
  assert.equal(Array.from(cut).length, 140);
  assert.ok(cut.endsWith('…'));
  const emoji = '🙂'.repeat(200);
  assert.equal(Array.from(shortText(emoji)).length, 140, 'surrogate pairs count once');
  assert.equal(shortText('  two\n\nlines  '), 'two lines');
});

test('the role is shown, or the short description when there is no role', () => {
  assert.deepEqual(pairSummary({id: 'a', role: 'Reviews APIs', description: 'Long'}), {kind: 'role', text: 'Reviews APIs'});
  assert.deepEqual(pairSummary({id: 'a', role: ' ', description: 'd'.repeat(300)}).kind, 'description');
  assert.equal(Array.from(pairSummary({id: 'a', role: '', description: 'd'.repeat(300)}).text).length, 140);
  assert.deepEqual(pairSummary(undefined), {kind: 'none', text: ''});
});

test('skipped pairs leave the suggestions in either order and stay listed for "show again"', () => {
  const pairs = candidatePairs([{skill_ids: ['a', 'b'], category: null, reasons: [role]}, {skill_ids: ['a', 'c'], category: null, reasons: [role]}]);
  const {shown, skipped} = splitSkipped(pairs, [{skill_ids: ['b', 'a']}]);
  assert.deepEqual(shown.map(p => p.key), ['a+c']);
  assert.deepEqual(skipped.map(p => p.key), ['a+b']);
  assert.equal(pairKey('b', 'a'), pairKey('a', 'b'));
});
