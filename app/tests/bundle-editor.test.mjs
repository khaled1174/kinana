import {test} from 'node:test';
import assert from 'node:assert/strict';
import {previewMatches, afterConfirm} from '../src/lib/bundle-editor.ts';

const bundle = {name: 'web', title: 'Web', agents: ['claude', 'codex'], skills: [{id: 'a', role: 'primary'}, {id: 'b', role: 'secondary', group: 'ui'}]};

test('a preview answer counts only for the bundle that was sent', () => {
  assert.equal(previewMatches(bundle, structuredClone(bundle)), true);
  // Changed while the preview was on its way: the confirm must not send it.
  assert.equal(previewMatches(bundle, {...bundle, agents: ['claude']}), false);
  assert.equal(previewMatches(bundle, {...bundle, skills: [{id: 'a', role: 'secondary'}, bundle.skills[1]]}), false);
  assert.equal(previewMatches(bundle, {...bundle, skills: [bundle.skills[0], {id: 'b', role: 'secondary'}]}), false);
});

test('a save whose index refresh failed keeps the dialog open with its notice', () => {
  const failed = {committed: true, warnings: ['Bundle saved; index refresh failed: locked'], diagnostic_codes: ['BUNDLE_PUBLICATION_NOTICE']};
  assert.deepEqual(afterConfirm(failed), {saved: true, close: false, codes: ['BUNDLE_PUBLICATION_NOTICE']});
  assert.deepEqual(afterConfirm({committed: true, warnings: []}), {saved: true, close: true, codes: []});
  assert.deepEqual(afterConfirm({committed: false, warnings: []}), {saved: false, close: true, codes: []});
});
