// Explicit readiness after picking a Radix Select option: the list has closed
// and focus is back on the trigger. Without it, a following click could land
// while the closing list still returns focus, and the focused element would
// depend on timing (Mac gallery review, 2026-11-27).
export async function selectClosed(testId) {
  await browser.waitUntil(() => browser.execute(id =>
    !document.querySelector('[role="listbox"]') &&
    document.activeElement?.getAttribute('data-testid') === id, testId),
  {timeoutMsg: `Select ${testId} did not close with focus on its trigger`});
}
