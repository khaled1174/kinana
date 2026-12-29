import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {claudeFieldsShown, claudeFieldsState} from '../src/lib/claude-choice.ts';
import {piFieldsShown, piChoiceFields, choosePiProvider, choosePiModel, patchPi, PI_DEFAULT, PI_NONE} from '../src/lib/pi-choice.ts';

// 0.7 item 2 (owner, 2026-11-30): one model list that follows the chosen
// agent. Claude: Claude's model and effort, as before. Pi: Pi's provider and
// model from the same list as the Pi section. Saving and sending do not
// change, and choosing one agent never reaches the other's choice.

const words = {choose: 'Choose a provider', notListed: "not in Pi's list", piDefault: m => `Pi default (${m})`};
// The same two providers as the e2e fixture (tests/support, pi list "ok").
const list = {state: 'ok', list: {version: '1.5.2', skipped_rows: 0, providers: [
  {id: 'openai-codex', default_model: 'gpt-6.1-sol', default_listed: true, models: [{id: 'gpt-5.5'}, {id: 'gpt-6.1-sol'}]},
  {id: 'local-lab', default_model: null, default_listed: false, models: [{id: 'lab-model-a'}, {id: 'lab-model-b'}]},
  {id: 'gone-default', default_model: 'old-1', default_listed: false, models: [{id: 'new-2'}]},
]}};
const savedPi = {enabled: true, provider: 'openai-codex', model: '', thinking: 'high', account: 'subscription'};
const savedClaude = {model: 'sonnet', effort: 'high'};
const src = file => readFileSync(new URL(`../src/${file}`, import.meta.url), 'utf8');

test('Claude shows Claude fields only; Pi shows Pi fields only; every other agent keeps Claude fields', () => {
  assert.equal(claudeFieldsShown('claude'), true);
  assert.equal(piFieldsShown('claude'), false);
  assert.equal(claudeFieldsShown('pi'), false);
  assert.equal(piFieldsShown('pi'), true);
  for (const agent of ['auto', 'keywords', 'codex', '']) {
    assert.equal(claudeFieldsShown(agent), true, agent);
    assert.equal(piFieldsShown(agent), false, agent);
  }
});

test('the Pi pickers: provider options, "Pi default" and the models of the chosen provider', () => {
  const fields = piChoiceFields(list, savedPi, words);
  assert.equal(fields.mode, 'list');
  assert.equal(fields.providerValue, 'openai-codex');
  assert.deepEqual(fields.providerOptions.map(o => o.label), ['openai-codex', 'local-lab', 'gone-default']);
  assert.equal(fields.modelValue, PI_DEFAULT);
  assert.deepEqual(fields.modelOptions.map(o => o.label), ['Pi default (gpt-6.1-sol)', 'gpt-5.5', 'gpt-6.1-sol']);
  assert.equal(fields.noDefault, false);
  assert.equal(fields.defaultMissing, undefined);
  // No provider yet: a disabled placeholder and no model list.
  const none = piChoiceFields(list, {...savedPi, provider: ''}, words);
  assert.equal(none.providerValue, PI_NONE);
  assert.deepEqual(none.providerOptions[0], {value: PI_NONE, label: 'Choose a provider', disabled: true});
  assert.equal(none.provider, undefined);
  assert.deepEqual(none.modelOptions, []);
  // A saved provider or model Pi no longer lists stays visible, marked.
  const gone = piChoiceFields(list, {...savedPi, provider: 'old-provider'}, words);
  assert.deepEqual(gone.providerOptions.at(-1), {value: 'old-provider', label: "old-provider (not in Pi's list)"});
  const oldModel = piChoiceFields(list, {...savedPi, model: 'gpt-4'}, words);
  assert.equal(oldModel.modelValue, 'gpt-4');
  assert.deepEqual(oldModel.modelOptions.at(-1), {value: 'gpt-4', label: "gpt-4 (not in Pi's list)"});
  // No default in Pi; a default that is not listed.
  const lab = piChoiceFields(list, {...savedPi, provider: 'local-lab', model: 'lab-model-a'}, words);
  assert.equal(lab.noDefault, false);
  assert.equal(piChoiceFields(list, {...savedPi, provider: 'local-lab', model: ''}, words).noDefault, true);
  assert.deepEqual(lab.modelOptions.map(o => o.value), ['lab-model-a', 'lab-model-b']);
  const missing = piChoiceFields(list, {...savedPi, provider: 'gone-default', model: 'new-2'}, words);
  assert.equal(missing.defaultMissing, undefined);
  assert.equal(piChoiceFields(list, {...savedPi, provider: 'gone-default', model: ''}, words).defaultMissing, 'old-1');
  assert.deepEqual(missing.modelOptions[0], {value: PI_DEFAULT, label: 'Pi default (old-1)', disabled: true});
});

test('while Pi\'s list is read, or when it cannot be read or is empty, the pickers follow the Pi section', () => {
  assert.deepEqual(piChoiceFields({state: 'loading'}, savedPi, words), {mode: 'loading'});
  for (const state of [{state: 'idle'}, {state: 'error', error: {code: 'AGENT', reason_code: 'AGENT_EXIT_FAILED', message: ''}}, {state: 'ok', list: {version: '1.5.2', skipped_rows: 0, providers: []}}]) {
    assert.deepEqual(piChoiceFields(state, savedPi, words), {mode: 'manual'}, state.state);
  }
});

test('choosing a provider or a model changes only provider and model', () => {
  const lab = patchPi(savedPi, choosePiProvider(list, 'local-lab'));
  assert.deepEqual(lab, {...savedPi, provider: 'local-lab', model: 'lab-model-a'});
  const codex = patchPi(lab, choosePiProvider(list, 'openai-codex'));
  assert.deepEqual(codex, {...savedPi, provider: 'openai-codex', model: ''});
  assert.deepEqual(patchPi(codex, choosePiModel('gpt-5.5')), {...savedPi, model: 'gpt-5.5'});
  assert.deepEqual(patchPi(codex, choosePiModel(PI_DEFAULT)), {...savedPi, model: ''});
  // A provider id that is not in the list changes nothing.
  assert.equal(choosePiProvider(list, 'nope'), null);
  assert.equal(patchPi(savedPi, null), savedPi);
});

// The screen's save sends `pi` (the Pi settings on screen) and `claude`
// (claudeFieldsState(...).save), exactly as before 0.7.
function save(agent, screen) {
  const claude = claudeFieldsState({agent, kind: screen.kind, claude: screen.claude, saved: savedClaude, configured: true});
  return {classification_agent: agent, pi: screen.pi, claude: claude.save, unsaved: claude.unsaved, incomplete: claude.incomplete};
}

test('saving with Pi chosen sends the new Pi choice and keeps the saved Claude choice', () => {
  // A Claude choice left on screen (changed, or custom and empty) before switching to Pi.
  for (const claude of [{kind: 'opus', claude: {model: 'opus', effort: 'max'}}, {kind: 'custom', claude: {model: '', effort: ''}}]) {
    const pi = patchPi(patchPi(savedPi, choosePiProvider(list, 'local-lab')), choosePiModel('lab-model-b'));
    const sent = save('pi', {...claude, pi});
    assert.deepEqual(sent.claude, savedClaude);
    assert.deepEqual(sent.pi, {...savedPi, provider: 'local-lab', model: 'lab-model-b'});
    assert.equal(sent.unsaved, false, 'hidden Claude fields hold the classify buttons');
    assert.equal(sent.incomplete, false, 'hidden Claude fields hold the save buttons');
  }
});

test('saving with Claude chosen sends the new Claude choice and the Pi settings untouched', () => {
  for (const agent of ['claude', 'auto']) {
    const sent = save(agent, {kind: 'opus', claude: {model: 'opus', effort: 'max'}, pi: savedPi});
    assert.deepEqual(sent.claude, {model: 'opus', effort: 'max'});
    assert.equal(sent.pi, savedPi);
    assert.deepEqual(sent.pi, {enabled: true, provider: 'openai-codex', model: '', thinking: 'high', account: 'subscription'});
  }
});

test('one source: both places render the same component with the same list, value and onChange', () => {
  const screen = src('components/SettingsScreen.tsx');
  const section = src('components/PiSettings.tsx');
  // The agent area and the Pi section share the Pi state and its handler.
  assert.match(screen, /<PiModelFields t=\{t\} value=\{pi\} onChange=\{changePi\} ids="settings-pi-" place="agent"\/>/);
  assert.match(screen, /<PiSettingsSection t=\{t\} value=\{pi\} [^\n]*?onChange=\{changePi\}\/>/);
  assert.match(section, /<PiModelFields t=\{t\} value=\{value\} onChange=\{onChange\} ids="pi-" place="section"\/>/);
  // One list for both: the provider wraps the whole tab, the agent area and the Pi section.
  const tab = screen.match(/<TabsContent value="sources">([\s\S]*?)<\/TabsContent>/)[1];
  assert.match(tab, /^<PiListProvider enabled=\{pi\.enabled\}>[\s\S]*\{claudeFields\}[\s\S]*<PiSettingsSection [\s\S]*<\/PiListProvider>$/);
  assert.equal((section.match(/useState<PiListState>/g) ?? []).length, 1, 'one list state');
  // Options are built only in lib/pi-choice.ts.
  assert.equal((section.match(/piChoiceFields\(/g) ?? []).length, 1);
  for (const text of [screen, section]) assert.doesNotMatch(text, /providers\.map\(|provider\.models\.map\(/);
  // The same input gives the same pickers in both places.
  assert.deepEqual(piChoiceFields(list, savedPi, words), piChoiceFields(list, savedPi, words));
});

test('no agent reaches the other\'s choice, and classification waits for unsaved choices', () => {
  const screen = src('components/SettingsScreen.tsx');
  // Changing the agent sets the agent only.
  assert.match(screen, /<Choice testId="settings-agent" [^\n]*onChange=\{agent=>edit\(\{agent\}\)\}\/>/);
  // The Claude fields change the Claude choice only.
  const claudeBlock = screen.slice(screen.indexOf('<Choice testId="settings-claude-model"'), screen.indexOf('{settings?.config&&<div className={claudeUnsaved'));
  assert.ok(claudeBlock.length > 100);
  assert.doesNotMatch(claudeBlock, /setPi|changePi/);
  // The Pi handler changes the Pi settings (and leaves Pi as the agent only while Pi is on).
  assert.match(screen, /const changePi=\(pi:typeof fields\.pi\)=>edit\(\{pi,agent:!pi\.enabled&&agent==="pi"\?"auto":agent\}\);/);
  assert.doesNotMatch(src('components/PiSettings.tsx'), /setClaude|classification_claude/);
  // The save is unchanged: the Pi settings and the Claude save of claudeFieldsState.
  assert.match(screen, /pi,claude:claudeState\.save,/);
  for (const id of ['settings-classify-all', 'settings-classify-pending', 'classify-recent-import']) {
    const button = screen.split('data-testid="' + id + '"')[1].split(' onClick=')[0];
    assert.match(button, /disabled=\{[^}]*classifyWaits\}/);
  }
});

test('the desktop previews the exact isolated Pi version selected for confirmation', async (t) => {
  const {api} = await import('../src/bridge.ts');
  const {mockIPC, clearMocks} = await import('@tauri-apps/api/mocks');
  globalThis.window = {};
  t.after(() => { clearMocks(); delete globalThis.window; });
  const calls = [];
  mockIPC((command, args) => { calls.push([command, args]); });
  await api.previewClassify('example', false, 'pi');
  await api.previewClassify('example', false, 'pi', undefined, false, false, '9.9.0');
  assert.deepEqual(calls.map(([command, args]) => [command, args.piUnreviewed ?? null]),
    [['preview_classify', null], ['preview_classify', '9.9.0']]);
});
