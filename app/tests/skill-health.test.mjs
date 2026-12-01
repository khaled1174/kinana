import {test} from 'node:test';
import assert from 'node:assert/strict';
import {loadRows, previewWarning, anyEnabled, reportField, levelAction} from '../src/lib/skill-health.ts';
import {ruleText, fill, healthMessages} from '../src/health-i18n.ts';
import {reasonText} from '../src/reasons.ts';

test('three agent rows always show; spec hints and style suggestions come from the any row', () => {
  const rows = loadRows([
    {agent: 'codex', status: 'loads_with_caveat', findings: [{rule: 'CX-2', category: 'docs', effect: 'loads_with_caveat', source: 'learn.chatgpt.com/docs/build-skills', read_on: '2026-11-28'}]},
    {agent: 'any', status: 'hint', findings: [{rule: 'AS-2', category: 'spec', effect: 'hint'}, {rule: 'ST-1', category: 'style', effect: 'hint'}]},
  ]);
  assert.deepEqual(rows.agents.map(r => [r.agent, r.status]), [['claude', 'loads'], ['codex', 'loads_with_caveat'], ['cursor', 'loads']]);
  assert.deepEqual(rows.spec.map(f => f.rule), ['AS-2']);
  assert.deepEqual(rows.style.map(f => f.rule), ['ST-1']);
});

test('the preview line appears only when the load status is not «يُحمَّل»', () => {
  const rows = [
    {agent: 'cursor', status: 'contradicts_docs', findings: [{rule: 'CU-1', category: 'docs', effect: 'contradicts_docs'}, {rule: 'CU-3', category: 'docs', effect: 'loads'}]},
    {agent: 'claude', status: 'loads', findings: [{rule: 'CL-4', category: 'docs', effect: 'loads'}]},
  ];
  assert.deepEqual(previewWarning(rows, 'cursor'), {status: 'contradicts_docs', rules: ['CU-1']});
  assert.equal(previewWarning(rows, 'claude'), null);
  assert.equal(previewWarning(rows, 'codex'), null);
});

test('agent text is raw: hidden characters are escaped, line breaks kept, withheld is marked', () => {
  assert.deepEqual(reportField('Click [here](https://x)\nthen‮evil'), {kind: 'text', lines: ['Click [here](https://x)', 'then\\u{202e}evil']});
  assert.deepEqual(reportField(null), {kind: 'withheld'});
  assert.deepEqual(reportField(undefined), {kind: 'absent'});
});

test('levels and the switch', () => {
  assert.equal(anyEnabled([]), false);
  assert.equal(anyEnabled([{level: 0}, {level: 1}]), true);
  assert.equal(levelAction(0), 'raise');
  assert.equal(levelAction(1), 'lower');
});

test('every C18 rule and every new code has Arabic and English text', () => {
  for (const rule of ['CL-1', 'CL-2', 'CL-4', 'CX-2', 'CX-3', 'CU-1', 'CU-2', 'CU-3', 'AS-1', 'AS-2', 'AS-3', 'ST-1', 'ST-2', 'ST-3', 'ST-4']) {
    assert.notEqual(ruleText(rule, 'ar'), rule);
    assert.match(ruleText(rule, 'ar'), /[؀-ۿ]/);
    assert.notEqual(ruleText(rule, 'en'), rule);
  }
  for (const code of ['SKILL_HEALTH_OFF', 'REPORT_FIELD_INVALID', 'REPORT_TOO_LARGE', 'REPORT_LIMIT_REACHED', 'REPORT_STATE_UNREADABLE', 'HEALTH_ACKNOWLEDGEMENT_REQUIRED', 'HEALTH_CONFIRMATION_REQUIRED', 'HEALTH_LEVEL_INVALID', 'HEALTH_PREVIEW_CHANGED', 'PROJECT_NOT_REGISTERED', 'EVALS_TOO_LARGE', 'EVALS_NOT_JSON', 'EVALS_SCHEMA', 'EVALS_NAME_MISMATCH', 'EVALS_DUPLICATE_ID', 'EVALS_FILE_MISSING']) {
    assert.doesNotMatch(reasonText(code, 'en'), /unknown notice/, code);
    assert.match(reasonText(code, 'ar'), /[؀-ۿ]/, code);
  }
  assert.deepEqual(Object.keys(healthMessages.ar).sort(), Object.keys(healthMessages.en).sort());
  assert.equal(healthMessages.ar.agentText, 'نص كتبه وكيل؛ لا يُنفَّذ');
  assert.equal(healthMessages.ar.withheld, 'محجوب: قد يحوي قيمة سرية');
  assert.equal(fill('{n} من {m}', {n: 3, m: 12}, 'en'), '3 من 12');
});

// H14 (2026-11-28): in the live acceptance the agent did not send a report
// on its own, so level 1 is marked experimental (owner's decision). The
// same sentence shows in both empty states of «صحة المهارة», text only.
test('both empty states of the skill health section say that level 1 is experimental', async () => {
  const {readFile} = await import('node:fs/promises');
  assert.equal(healthMessages.ar.experimental, 'المستوى 1 تجريبي: أمر kinana report يعمل، لكن لا يُضمن أن يرسل الوكيل التقرير من نفسه. يمكنك أن تطلبه منه صراحة.');
  assert.equal(healthMessages.en.experimental, 'Level 1 is experimental: kinana report works, but an agent may not send a report on its own. You can ask it to send one.');
  const source = await readFile(new URL('../src/components/SkillHealth.tsx', import.meta.url), 'utf8');
  const noLevel = source.slice(source.indexOf('data-testid="health-reports-off"'), source.indexOf('</div>:<>'));
  assert.match(noLevel, /data-testid="health-experimental">\{h\.experimental\}</);
  const noReports = source.slice(source.indexOf('{h.noReports}'), source.indexOf('agent-text-note'));
  assert.match(noReports, /data-testid="health-experimental">\{h\.experimental\}</);
  assert.equal(source.split('{h.experimental}').length - 1, 2);
});
