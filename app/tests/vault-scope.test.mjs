import {test} from 'node:test';
import assert from 'node:assert/strict';
import {forVault} from '../src/lib/vault-scope.ts';

test('bundle cards read from the previous vault are not shown after switching vaults', () => {
  const first = {vault: '/Vaults/first', items: [{name: 'web', title: 'Web'}]};
  assert.deepEqual(forVault(first, '/Vaults/first'), first.items);
  // Switched, and the second vault's bundles have not arrived (or failed).
  assert.deepEqual(forVault(first, '/Vaults/second'), []);
  assert.deepEqual(forVault(first, undefined), []);
  assert.deepEqual(forVault(undefined, '/Vaults/first'), []);
});

// Cross-review of 53: the overlap groups were held without their vault, so
// after a switch "Alternatives" on a stale pair opened the bundle editor for
// the new vault with the previous vault's skill ids.
test('overlap groups read from the previous vault are not shown after switching vaults', async () => {
  const {heldFor} = await import('../src/lib/vault-scope.ts');
  const groups = {candidates: [{skill_ids: ['api-review', 'code-review'], category: null, reasons: []}], warnings: []};
  const first = {vault: '/Vaults/first', value: groups};
  assert.equal(heldFor(first, '/Vaults/first'), groups);
  // Switched, and the second vault's groups have not arrived (or failed).
  assert.equal(heldFor(first, '/Vaults/second'), undefined);
  assert.equal(heldFor(first, undefined), undefined);
  assert.equal(heldFor(undefined, '/Vaults/first'), undefined);
});
