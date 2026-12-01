import {test} from 'node:test';
import assert from 'node:assert/strict';
import {countText, rankSpread} from '../src/lib/skill-spread.ts';

const skill = (id, name, count) => ({id, name, projects: Array.from({length: count}, (_, i) => ({path: `/p/${i}`, name: `p${i}`, agents: ['claude']}))});

test('skills are ranked by spread, most projects first, without changing the input', () => {
  const skills = [skill('gamma', 'Gamma', 0), skill('alpha', 'Alpha', 2), skill('beta', 'Beta', 3)];
  assert.deepEqual(rankSpread(skills, 'en').map(s => s.id), ['beta', 'alpha', 'gamma']);
  assert.deepEqual(skills.map(s => s.id), ['gamma', 'alpha', 'beta']);
});

test('ties are ordered by name in the interface language, then by ID', () => {
  assert.deepEqual(rankSpread([skill('b2', 'باء', 1), skill('a1', 'ألف', 1)], 'ar').map(s => s.id), ['a1', 'b2']);
  assert.deepEqual(rankSpread([skill('z', 'Same', 1), skill('y', 'same', 1)], 'en').map(s => s.id), ['y', 'z'], 'names equal but for case fall back to the ID');
  assert.deepEqual(rankSpread([skill('n10', 'skill 10', 1), skill('n9', 'skill 9', 1)], 'en').map(s => s.id), ['n9', 'n10']);
});

test('local skills without IDs rank the same way', () => {
  const local = [{name: 'one', projects: [1]}, {name: 'two', projects: [1, 2]}];
  assert.deepEqual(rankSpread(local, 'en').map(s => s.name), ['two', 'one']);
});

test('the count names N of M with the interface digits', () => {
  assert.equal(countText('Enabled in {n} of {m} projects', 2, 5, 'en'), 'Enabled in 2 of 5 projects');
  const ar = new Intl.NumberFormat('ar');
  assert.equal(countText('مفعّلة في {n} من {m} مشاريع', 12, 30, 'ar'), `مفعّلة في ${ar.format(12)} من ${ar.format(30)} مشاريع`);
});
