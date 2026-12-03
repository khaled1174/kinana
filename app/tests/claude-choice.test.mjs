import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {claudeFieldsShown, claudeFieldsState, piModelNote, PI_SECTION_ID, isActivationKey, goToSection, sectionButtonHandlers} from '../src/lib/claude-choice.ts';

// rc3 (owner, 2026-11-29): with Pi as the classification agent the Claude
// model list gives way to a line pointing to the Pi section; with Claude
// everything stays as it was.
const saved = {model: 'sonnet', effort: 'high'};

test('Pi hides the Claude fields; Claude, auto, keywords and codex keep them', () => {
  assert.equal(claudeFieldsShown('pi'), false);
  for (const agent of ['claude', 'auto', 'keywords', 'codex']) assert.equal(claudeFieldsShown(agent), true, agent);
});

test('Claude: the fields, the unsaved state and the save are unchanged', () => {
  const same = claudeFieldsState({agent: 'claude', kind: 'sonnet', claude: {model: 'sonnet', effort: 'high'}, saved, configured: true});
  assert.deepEqual(same, {shown: true, incomplete: false, unsaved: false, save: {model: 'sonnet', effort: 'high'}});
  const changed = claudeFieldsState({agent: 'claude', kind: 'opus', claude: {model: 'opus', effort: 'high'}, saved, configured: true});
  assert.deepEqual(changed, {shown: true, incomplete: false, unsaved: true, save: {model: 'opus', effort: 'high'}});
  const custom = claudeFieldsState({agent: 'claude', kind: 'custom', claude: {model: '  ', effort: ''}, saved, configured: true});
  assert.equal(custom.incomplete, true);
  assert.equal(custom.unsaved, true);
  const trimmed = claudeFieldsState({agent: 'claude', kind: 'custom', claude: {model: ' claude-opus-5-5 ', effort: ''}, saved, configured: true});
  assert.deepEqual(trimmed.save, {model: 'claude-opus-5-5', effort: ''});
  const noVault = claudeFieldsState({agent: 'claude', kind: 'opus', claude: {model: 'opus', effort: ''}, saved, configured: false});
  assert.equal(noVault.unsaved, false);
});

test('Pi: hidden fields block nothing and a save keeps the saved Claude choice', () => {
  // An unsaved or incomplete Claude choice left on screen before switching
  // to Pi neither holds the classify and save buttons nor reaches box.toml.
  for (const [kind, claude] of [['opus', {model: 'opus', effort: 'max'}], ['custom', {model: '', effort: ''}], ['sonnet', {model: 'sonnet', effort: 'high'}]]) {
    const state = claudeFieldsState({agent: 'pi', kind, claude, saved, configured: true});
    assert.deepEqual(state, {shown: false, incomplete: false, unsaved: false, save: {model: 'sonnet', effort: 'high'}}, kind);
  }
  // Back to Claude: the choice on screen is still there, and still unsaved.
  const back = claudeFieldsState({agent: 'claude', kind: 'opus', claude: {model: 'opus', effort: 'max'}, saved, configured: true});
  assert.deepEqual(back, {shown: true, incomplete: false, unsaved: true, save: {model: 'opus', effort: 'max'}});
});

test('the Pi line names the Pi section in both languages and links to its id', () => {
  // 0.7 item 2: Pi's provider and model are chosen above the line now; the
  // line points to the rest of the Pi settings.
  assert.equal(piModelNote.ar.text, 'باقي إعدادات Pi في قسم «Pi — تجريبي».');
  assert.equal(piModelNote.en.text, 'Pi\'s other settings are in the “Pi — experimental” section.');
  assert.ok(piModelNote.ar.link && piModelNote.en.link);
  assert.equal(PI_SECTION_ID, 'pi-settings');
});

// 0.7 item 1 (owner, 2026-11-30): "Go to the section" is a button styled as
// a link and works with Enter and Space. A tiny fake page: a URL hash, a
// scroll position, a Pi section with its heading, and the focused element.
function fakePage() {
  const page = {hash: '', scrolled: [], focused: null, focusOptions: null};
  const heading = {tag: 'H2', focus(options) { page.focused = 'H2'; page.focusOptions = options; }};
  page.section = {
    scrollIntoView(options) { page.scrolled.push(options); },
    querySelector(selector) { return selector === 'h2' ? heading : null; },
  };
  page.find = () => page.section;
  return page;
}
function fakeEvent(key) {
  const event = {key, prevented: false, preventDefault() { event.prevented = true; }};
  return event;
}

test('click, Enter and Space go to the Pi section and focus its heading; the hash stays', () => {
  for (const [name, press] of [
    ['click', h => h.onClick(fakeEvent(undefined))],
    ['Enter', h => h.onKeyDown(fakeEvent('Enter'))],
    ['Space', h => h.onKeyDown(fakeEvent(' '))],
    ['Spacebar', h => h.onKeyDown(fakeEvent('Spacebar'))],
  ]) {
    const page = fakePage();
    const handlers = sectionButtonHandlers(page.find, () => false);
    press(handlers);
    assert.deepEqual(page.scrolled, [{block: 'start', behavior: 'smooth'}], name);
    assert.equal(page.focused, 'H2', name);
    assert.deepEqual(page.focusOptions, {preventScroll: true}, name);
    assert.equal(page.hash, '', name);
  }
});

test('the default of click, Enter and Space is prevented (no second click, no page scroll on Space)', () => {
  const page = fakePage();
  const handlers = sectionButtonHandlers(page.find, () => false);
  for (const key of ['Enter', ' ']) {
    const event = fakeEvent(key);
    handlers.onKeyDown(event);
    assert.equal(event.prevented, true, key);
  }
  const click = fakeEvent(undefined);
  handlers.onClick(click);
  assert.equal(click.prevented, true);
});

test('other keys do nothing and keep their default', () => {
  for (const key of ['Tab', 'Escape', 'ArrowDown', 'a', 'Shift', 'PageDown', '', undefined]) {
    const page = fakePage();
    const event = fakeEvent(key);
    sectionButtonHandlers(page.find, () => false).onKeyDown(event);
    assert.deepEqual(page.scrolled, [], String(key));
    assert.equal(page.focused, null, String(key));
    assert.equal(event.prevented, false, String(key));
    assert.equal(page.hash, '', String(key));
    assert.equal(isActivationKey(key), false, String(key));
  }
  for (const key of ['Enter', ' ', 'Spacebar']) assert.equal(isActivationKey(key), true, key);
});

test('reduced motion scrolls without animation; a missing section is a no-op', () => {
  const page = fakePage();
  sectionButtonHandlers(page.find, () => true).onKeyDown(fakeEvent('Enter'));
  assert.deepEqual(page.scrolled, [{block: 'start', behavior: 'auto'}]);
  assert.equal(goToSection(null, false), false);
  const event = fakeEvent(' ');
  assert.doesNotThrow(() => sectionButtonHandlers(() => null, () => false).onKeyDown(event));
  assert.equal(event.prevented, true);
});

test('the screen renders a native button (type="button", no href) wired to both handlers', () => {
  const source = readFileSync(new URL('../src/components/SettingsScreen.tsx', import.meta.url), 'utf8');
  const button = source.match(/<button [^>]*data-testid="settings-claude-pi-link"[^>]*>/)?.[0];
  assert.ok(button, 'no <button> with data-testid="settings-claude-pi-link"');
  assert.match(button, /type="button"/);
  assert.match(button, /className="settings-link"/);
  assert.match(button, /onClick=\{goToPi\.onClick\}/);
  assert.match(button, /onKeyDown=\{goToPi\.onKeyDown\}/);
  assert.doesNotMatch(button, /href=/);
  assert.doesNotMatch(source, /<a [^>]*settings-claude-pi-link/);
  assert.match(source, /sectionButtonHandlers\(\(\)=>document\.getElementById\(PI_SECTION_ID\)/);
});
