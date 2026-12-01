// A spec scrolls an element into view once, then takes its screenshot. The
// parity capture then switches language and size; before this, the scroll
// offset carried over in pixels, so a view showed whatever sat at that offset
// with the other build's text metrics. In the 2026-11-28 review this moved the
// shared r6-auto-approve-setting views 32 px against 0.4 (every element by the
// same 32 px, the layout identical). The capture now repeats the spec's own
// scroll in every view once it has settled.
//
// target: {element, selector, options} from the spec's last scrollIntoView.
// io.scroll(element, options) scrolls a live element and returns false when
// the reference is stale; io.find(selector) looks the element up again.
// Returns what was done, for the capture record.
export async function replayScroll(target, io) {
  if (!target) return 'none';
  if (await io.scroll(target.element, target.options)) return 'replayed';
  if (target.selector) {
    const fresh = await io.find(target.selector);
    if (fresh && await io.scroll(fresh, target.options)) return 'replayed-by-selector';
  }
  return 'not-shown';
}
