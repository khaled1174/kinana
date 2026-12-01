import {test} from 'node:test';
import assert from 'node:assert/strict';
import {claudeFieldsShown, claudeFieldsState, piModelNote, PI_SECTION_ID} from '../src/lib/claude-choice.ts';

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
  assert.equal(piModelNote.ar.text, 'موديل Pi يُضبط في قسم «Pi — تجريبي».');
  assert.match(piModelNote.en.text, /“Pi — experimental” section/);
  assert.ok(piModelNote.ar.link && piModelNote.en.link);
  assert.equal(PI_SECTION_ID, 'pi-settings');
});
