import {test} from 'node:test';
import assert from 'node:assert/strict';
import {undoOfferAfter} from '../src/lib/undo-offer.ts';

test('a change saved elsewhere offers Undo; an action that saved nothing withdraws it', () => {
  assert.equal(undoOfferAfter(false, 'saved'), true);
  assert.equal(undoOfferAfter(true, 'unchanged'), false);
});

test('the offer belongs to the vault it came from and ends with the undo', () => {
  // Another vault was chosen on the vault screen: the offer was for the previous one.
  assert.equal(undoOfferAfter(true, 'vault-chosen'), false);
  // The undo ran: offering it again would revert the revert.
  assert.equal(undoOfferAfter(true, 'undone'), false);
  // The undo failed: nothing was reverted, so the offer stays.
  assert.equal(undoOfferAfter(true, 'undo-failed'), true);
});
