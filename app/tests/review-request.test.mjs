import {test} from 'node:test';
import assert from 'node:assert/strict';
import {reviewRequested} from '../src/lib/review-request.ts';

// Review 29: Settings unmounts on every page change. A launch alert's
// request opens its review once; coming back to Settings later must not
// reopen it, and a new click on an alert opens it again.
test('a review request opens once and not again when Settings is reopened', () => {
  let requested = 0, opened = 0;
  const visitSettings = () => {
    if (!reviewRequested(requested, opened)) return false;
    opened = requested;
    return true;
  };
  assert.equal(visitSettings(), false, 'no request, no review');
  requested += 1;
  assert.equal(visitSettings(), true, 'the alert opens the review');
  assert.equal(visitSettings(), false, 'back to Settings: no review without a request');
  requested += 1;
  assert.equal(visitSettings(), true, 'a new request opens it again');
});
