import {test} from 'node:test';
import assert from 'node:assert/strict';
import {loadRows, previewWarning, anyEnabled, reportField, levelAction, evalGuideLine} from '../src/lib/skill-health.ts';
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
  for (const code of ['SKILL_HEALTH_OFF', 'REPORT_FIELD_INVALID', 'REPORT_TOO_LARGE', 'REPORT_LIMIT_REACHED', 'REPORT_STATE_UNREADABLE', 'HEALTH_ACKNOWLEDGEMENT_REQUIRED', 'HEALTH_CONFIRMATION_REQUIRED', 'HEALTH_LEVEL_INVALID', 'HEALTH_PREVIEW_CHANGED', 'PROJECT_NOT_REGISTERED', 'EVALS_TOO_LARGE', 'EVALS_NOT_JSON', 'EVALS_SCHEMA', 'EVALS_NAME_MISMATCH', 'EVALS_DUPLICATE_ID', 'EVALS_FILE_MISSING', 'EVAL_MD_TOO_LARGE', 'EVAL_MD_NOT_UTF8', 'EVAL_MD_NOT_REGULAR']) {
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

// 0.8 (H19): evals/EVAL.md under the evals.json status, counts only.
test('evals/EVAL.md: nothing when absent, one line of counts when present, the reason when invalid', async () => {
  assert.deepEqual(evalGuideLine({status: 'absent'}, 'ar'), {kind: 'none'});
  assert.deepEqual(evalGuideLine(undefined, 'en'), {kind: 'none'});
  const present = {status: 'present', bytes: 120, lines: 8, substantive: true, sections: {questions: 2, behaviors: 1, negatives: 3, notes: 4}};
  const ar = n => new Intl.NumberFormat('ar').format(n);
  assert.deepEqual(evalGuideLine(present, 'ar'), {kind: 'present', text: `دليل الاختبارات evals/EVAL.md: ${ar(2)} أسئلة، ${ar(1)} سلوكيات، ${ar(3)} حالات سلبية`, headingsOnly: false});
  assert.deepEqual(evalGuideLine(present, 'en'), {kind: 'present', text: 'Test guide evals/EVAL.md: 2 questions, 1 behaviors, 3 negative cases', headingsOnly: false});
  assert.equal(evalGuideLine({...present, substantive: false}, 'ar').headingsOnly, true);
  assert.equal(healthMessages.ar.evalGuideHeadingsOnly, 'بلا محتوى غير العناوين');
  for (const code of ['EVAL_MD_TOO_LARGE', 'EVAL_MD_NOT_UTF8', 'EVAL_MD_NOT_REGULAR']) {
    for (const locale of ['ar', 'en']) {
      const line = evalGuideLine({status: 'invalid', reason_code: code}, locale);
      assert.deepEqual(line, {kind: 'invalid', code, text: healthMessages[locale].evalGuideInvalid, reason: reasonText(code, locale)});
    }
  }
  // Plain text in the component: no Markdown rendering, under the evals part.
  const {readFile} = await import('node:fs/promises');
  const source = await readFile(new URL('../src/components/SkillHealth.tsx', import.meta.url), 'utf8');
  const view = source.slice(source.indexOf('function EvalGuideView'), source.indexOf('/** One report'));
  assert.doesNotMatch(view, /dangerouslySetInnerHTML|Markdown|marked/);
  const evalsPart = source.slice(source.indexOf('data-testid="health-evals"'), source.indexOf('function SkillHealth') === -1 ? undefined : source.indexOf('/** 0.8: evals/EVAL.md'));
  assert.match(evalsPart, /<EvalGuideView health=\{health\} t=\{t\}\/>\n  <\/section>\n <\/section>;/);
});

// 0.8 item 45 (owner, KIN-16 item 1): the status names the file that was
// read, and each warning (root file, both files, expectations field, both
// fields) is its own line with its reason text.
test('item 45: the evals status names the file read and lists its warnings', async () => {
  const {evalsLines} = await import('../src/lib/skill-health.ts');
  const valid = {status: 'valid', count: 2, items: [], file: 'evals.json', warnings: ['EVALS_ROOT_FILE', 'EVALS_EXPECTATIONS_FIELD']};
  assert.deepEqual(evalsLines(valid, 'en'), {
    status: 'valid', text: '2 tests in evals.json. They are not run.',
    warnings: [{code: 'EVALS_ROOT_FILE', text: reasonText('EVALS_ROOT_FILE', 'en')}, {code: 'EVALS_EXPECTATIONS_FIELD', text: reasonText('EVALS_EXPECTATIONS_FIELD', 'en')}],
  });
  assert.equal(evalsLines({...valid, file: 'evals/evals.json', warnings: []}, 'ar').text, `${new Intl.NumberFormat('ar').format(2)} اختبار في evals/evals.json. لا تُشغَّل.`);
  const invalid = {status: 'invalid', reason_code: 'EVALS_SCHEMA', file: 'evals/evals.json', warnings: ['EVALS_BOTH_FILES']};
  assert.deepEqual(evalsLines(invalid, 'en'), {status: 'invalid', text: 'evals/evals.json is invalid', reason: reasonText('EVALS_SCHEMA', 'en'), code: 'EVALS_SCHEMA', warnings: [{code: 'EVALS_BOTH_FILES', text: reasonText('EVALS_BOTH_FILES', 'en')}]});
  assert.deepEqual(evalsLines({status: 'absent'}, 'en'), {status: 'absent', text: 'No evals/evals.json or evals.json.', warnings: []});
  for (const code of ['EVALS_ROOT_FILE', 'EVALS_BOTH_FILES', 'EVALS_EXPECTATIONS_FIELD', 'EVALS_BOTH_FIELDS']) {
    assert.match(reasonText(code, 'ar'), /[؀-ۿ]/, code);
    assert.doesNotMatch(reasonText(code, 'en'), /^Kinana could not|^Unknown/, code);
    assert.notEqual(reasonText(code, 'en'), reasonText('NEW_FUTURE_REASON', 'en'), code);
  }
  // The component shows each warning as its own line.
  const {readFile} = await import('node:fs/promises');
  const source = await readFile(new URL('../src/components/SkillHealth.tsx', import.meta.url), 'utf8');
  assert.match(source, /data-testid="evals-warning"/);
  assert.match(source, /evalsLines\(health\.evals,t\.locale\)/);
});

// KIN-26 (owner, RC2 notes, 0.8): in a project that is not registered,
// «تفعيل» is disabled with a line that says why, and the
// PROJECT_NOT_REGISTERED notice goes after any successful change in the
// project.
test('KIN-26: «تفعيل» waits for registration with its line, and the notice goes after a change', async () => {
  const {raiseState, errorAfterProjectChange} = await import('../src/lib/skill-health.ts');
  assert.deepEqual(raiseState({registered: false, busy: false}, 'ar'), {disabled: true, why: 'فعّل مهارة من كنانة أولاً عشان يتسجّل المشروع'});
  assert.deepEqual(raiseState({registered: false, busy: false}, 'en'), {disabled: true, why: 'Activate a skill from Kinana first so the project is registered.'});
  assert.deepEqual(raiseState({registered: true, busy: false}, 'ar'), {disabled: false, why: null});
  assert.deepEqual(raiseState({registered: true, busy: true}, 'ar'), {disabled: true, why: null});
  const notRegistered = {code: 'PROJECT_NOT_REGISTERED', message: 'x'};
  assert.equal(errorAfterProjectChange(notRegistered), null);
  const other = {code: 'HEALTH_ACKNOWLEDGEMENT_REQUIRED', message: 'y'};
  assert.equal(errorAfterProjectChange(other), other, 'other notices stay');
  assert.equal(errorAfterProjectChange(null), null);
  // The window wires both: the raise button and its line, and the clearing
  // on each successful change the projects screen counts.
  const {readFile} = await import('node:fs/promises');
  const health = await readFile(new URL('../src/components/ProjectHealth.tsx', import.meta.url), 'utf8');
  assert.match(health, /raiseState\(\{registered,busy\},t\.locale\)/);
  assert.match(health, /data-testid="health-not-registered"/);
  assert.match(health, /setError\(errorAfterProjectChange\)[^]*\[changes,registered\]/);
  const screen = await readFile(new URL('../src/components/ProjectsScreen.tsx', import.meta.url), 'utf8');
  assert.match(screen, /<ProjectHealth key=\{project\.path\} project=\{project\.path\} registered=\{project\.registered\} changes=\{changes\} t=\{t\}\/>/);
  assert.match(screen, /onSaved=\{async\(\)=>\{setNotice\(true\);setChanges\(n=>n\+1\);await refresh\(\);\}\}/);
});
