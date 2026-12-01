import {test} from 'node:test';
import assert from 'node:assert/strict';
import {agentChoiceState, agentLine, agentName, claudeMayRun, piAvailableNote, showPiAvailableNote, unsavedAgentText, usageText} from '../src/lib/classify-agent.ts';

// rc4 (owner, 2026-11-30, KIN-19): in rc3 the settings page showed Pi chosen
// and enabled (unsaved) while «تصنيف جميع المهارات» ran the saved Claude, and
// the window said "Claude Code limits" whatever the agent.
const off = {enabled: false, provider: '', model: '', thinking: '', account: ''};
const codex = {enabled: true, provider: 'openai-codex', model: '', thinking: '', account: 'subscription'};

test('the owner\'s rc3 case: Pi chosen and enabled on screen, Claude saved — classify waits for a save', () => {
  const state = agentChoiceState({agent: 'pi', savedAgent: 'claude', pi: codex, savedPi: off, configured: true});
  assert.deepEqual(state, {unsaved: true, unsavedParts: ['agent', 'pi']});
  assert.equal(unsavedAgentText('claude', 'ar'), 'لم يُحفظ اختيار الوكيل أو إعدادات Pi بعد، والتصنيف يستخدم المحفوظ: Claude. احفظ أولًا ليُستخدم ما تراه.');
  assert.match(unsavedAgentText('claude', 'en'), /classification uses the saved agent: Claude\./);
});

test('only the agent unsaved, or only the Pi settings unsaved, each holds the buttons', () => {
  assert.deepEqual(agentChoiceState({agent: 'auto', savedAgent: 'claude', pi: off, savedPi: off, configured: true}), {unsaved: true, unsavedParts: ['agent']});
  for (const field of ['enabled', 'provider', 'model', 'thinking', 'account']) {
    const changed = {...codex, [field]: field === 'enabled' ? false : 'x'};
    assert.deepEqual(agentChoiceState({agent: 'pi', savedAgent: 'pi', pi: changed, savedPi: codex, configured: true}), {unsaved: true, unsavedParts: ['pi']}, field);
  }
});

test('saved choices, or no vault yet, hold nothing', () => {
  for (const agent of ['claude', 'auto', 'pi', 'keywords']) {
    const pi = agent === 'pi' ? codex : off;
    assert.deepEqual(agentChoiceState({agent, savedAgent: agent, pi, savedPi: pi, configured: true}), {unsaved: false, unsavedParts: []}, agent);
  }
  assert.deepEqual(agentChoiceState({agent: 'pi', savedAgent: 'claude', pi: codex, savedPi: off, configured: false}), {unsaved: false, unsavedParts: []});
});

test('the window names the agent and the source; Claude only when Claude can run', () => {
  assert.equal(agentLine('claude', 'settings', false, 'ar'), 'الوكيل: Claude (من إعداد وكيل التصنيف)');
  assert.equal(agentLine('claude', 'settings', false, 'en'), 'Agent: Claude (from the classification agent setting)');
  assert.equal(agentLine('pi', 'settings', true, 'ar'), 'الوكيل: Pi — تجريبي (من إعداد وكيل التصنيف)');
  assert.equal(agentLine('keywords', 'window', false, 'ar'), 'الوكيل: الكلمات المفتاحية (من اختيارك في هذه النافذة)');
  assert.equal(agentLine('auto', 'settings', true, 'ar'), 'الوكيل: تلقائي — Claude أولًا، ثم Pi بموافقتك إن لزم (من إعداد وكيل التصنيف)');
  assert.equal(agentLine('auto', 'settings', false, 'ar'), 'الوكيل: تلقائي — Claude أولًا، ثم الكلمات المفتاحية (من إعداد وكيل التصنيف)');
  for (const locale of ['ar', 'en']) {
    for (const agent of ['pi', 'keywords']) {
      assert.doesNotMatch(agentLine(agent, 'settings', true, locale), /Claude/, `${agent} ${locale}`);
      assert.doesNotMatch(usageText(agent, locale), /Claude/, `${agent} ${locale}`);
    }
  }
});

test('usage: Claude limits for Claude, Claude and Pi for auto, the Pi provider for Pi, nothing for keywords', () => {
  assert.equal(usageText('claude', 'ar'), 'يستخدم ذلك حدود Claude Code عندك.');
  assert.match(usageText('auto', 'ar'), /حدود Claude Code.*مزوّد Pi/);
  assert.equal(usageText('pi', 'ar'), 'يستخدم ذلك حسابك عند مزوّد Pi المحدد في قسم Pi.');
  assert.equal(usageText('keywords', 'ar'), '');
  assert.deepEqual(['claude', 'auto', 'pi', 'keywords', 'codex'].map(claudeMayRun), [true, true, false, false, false]);
});

test('Pi section: enabling makes Pi available only, with a button while the saved agent is not Pi', () => {
  assert.equal(showPiAvailableNote(true, 'claude'), true);
  assert.equal(showPiAvailableNote(true, 'auto'), true);
  assert.equal(showPiAvailableNote(true, 'pi'), false);
  assert.equal(showPiAvailableNote(false, 'claude'), false);
  assert.deepEqual(piAvailableNote('claude', 'ar'), {text: 'تفعيل Pi يجعله متاحًا فقط. الوكيل الذي يصنّف يُحدَّد من «وكيل التصنيف»، والمحفوظ الآن: Claude.', button: 'اجعل Pi وكيل التصنيف'});
  assert.equal(piAvailableNote('auto', 'en').button, 'Make Pi the classification agent');
  assert.match(piAvailableNote('auto', 'ar').text, /المحفوظ الآن: تلقائي\.$/);
});

test('agent names match the settings list', () => {
  assert.deepEqual(['claude', 'pi', 'auto', 'keywords'].map(a => agentName(a, 'ar')), ['Claude', 'Pi — تجريبي', 'تلقائي', 'الكلمات المفتاحية']);
});
