import {test} from 'node:test';
import assert from 'node:assert/strict';
import {lineView, consentFacts, blockLines, codeParts, offLine, offSteps, agentsMdRefused} from '../src/lib/health-line.ts';
import {healthMessages} from '../src/health-i18n.ts';
import {reasonText} from '../src/reasons.ts';

const BLOCK = '<!-- kinana:skill-health:start -->\nIf a skill fails, load the `kinana` skill and follow its instruction for failed skills.\n<!-- kinana:skill-health:end -->\n';

test('the line is offered only for Claude at level 1, and a recorded line stays removable', () => {
  assert.equal(lineView(null), 'hidden');
  assert.equal(lineView({offered: false, record: null}), 'hidden');
  assert.equal(lineView({offered: true, record: null}), 'offer');
  assert.equal(lineView({offered: true, record: {file: '/p/CLAUDE.local.md'}}), 'written');
  // After lowering to 0 without removing it, the removal is still there.
  assert.equal(lineView({offered: false, record: {file: '/p/CLAUDE.local.md'}}), 'written');
});

test('the consent dialog shows the block line by line, its bytes, and whether the file is created', () => {
  const facts = consentFacts({action: 'create', block: BLOCK, block_bytes: 156, git_repository: false});
  assert.deepEqual(facts, {change: 'create', lines: BLOCK.split('\n').slice(0, 3), bytes: 156, git: false});
  assert.equal(consentFacts({action: 'append', block: BLOCK.replaceAll('\n', '\r\n'), block_bytes: 159, git_repository: true}).lines.length, 3);
  assert.equal(consentFacts({action: 'already_present', block: BLOCK, block_bytes: 156, git_repository: true}).change, 'already_present');
  assert.deepEqual(blockLines('a\r\nb\r\n'), ['a', 'b']);
});

test('code spans are marked and their backticks are not shown', () => {
  assert.deepEqual(codeParts(healthMessages.ar.lineGit), [
    {text: 'إذا كان المشروع مستودع git، سيظهر هذا التغيير في ', code: false},
    {text: 'git status', code: true},
    {text: '. كنانة لا تعمل commit.', code: false},
  ]);
  assert.deepEqual(codeParts(healthMessages.ar.lineGitignore).filter(part => part.code).map(part => part.text), ['CLAUDE.local.md', '.gitignore', '.gitignore']);
});

test('the dialog strings are the approved ones', () => {
  assert.equal(healthMessages.ar.lineGit, 'إذا كان المشروع مستودع git، سيظهر هذا التغيير في `git status`. كنانة لا تعمل commit.');
  assert.equal(healthMessages.ar.lineGitignore, 'توصي وثائق Claude Code بإضافة `CLAUDE.local.md` إلى `.gitignore`. كنانة لا يعدّل `.gitignore`.');
  assert.equal(healthMessages.ar.lineEverySession, 'يقرأ Claude Code هذا السطر في كل جلسة في هذا المشروع.');
  // The experimental badge stays until the live acceptance passes (8a).
  assert.equal(healthMessages.ar.lineExperimental, 'تجريبي');
  assert.match(healthMessages.ar.experimental, /^المستوى 1 تجريبي/);
});

test('lowering to 0 removes the recorded line first, checked by default', () => {
  assert.deepEqual(offLine(false, null, null), {kind: 'none'});
  const ready = offLine(true, {confirmation: 'hl1.x', action: 'remove_block', removed_bytes: 157}, null);
  assert.deepEqual(ready, {kind: 'ready', confirmation: 'hl1.x', action: 'remove_block', removed_bytes: 157});
  assert.deepEqual(offSteps(ready, true), ['remove_line', 'health_off']);
  assert.deepEqual(offSteps(ready, false), ['health_off']);
  // An edited block: the reason is shown, and only the level is lowered.
  const blocked = offLine(true, null, {code: 'SKILL_HEALTH_LINE_CONFLICT'});
  assert.deepEqual(blocked, {kind: 'blocked', code: 'SKILL_HEALTH_LINE_CONFLICT'});
  assert.deepEqual(offSteps(blocked, true), ['health_off']);
  assert.deepEqual(offSteps({kind: 'none'}, true), ['health_off']);
});

test('every new reason code has its Arabic and English text', () => {
  for (const code of ['AGENTS_MD', 'CONFLICT', 'PUBLICATION_CONFLICT', 'MARKER', 'NOT_UTF8', 'UNSAFE', 'LEVEL', 'AGENT', 'EXISTS', 'NOT_RECORDED', 'PREVIEW_CHANGED', 'STATE_UNREADABLE']) {
    const ar = reasonText(`SKILL_HEALTH_LINE_${code}`, 'ar'), en = reasonText(`SKILL_HEALTH_LINE_${code}`, 'en');
    assert.doesNotMatch(ar, /تعذّرت العملية أو ورد تنبيه غير معروف/, code);
    assert.doesNotMatch(en, /unknown notice/, code);
  }
  assert.match(reasonText('SKILL_HEALTH_LINE_AGENTS_MD', 'ar'), /AGENTS\.md/);
});

test('an AGENTS.md refusal adds that level 1 still works, without the automatic report', () => {
  assert.equal(agentsMdRefused({code: 'SKILL_HEALTH_LINE_AGENTS_MD'}), true);
  for (const error of [null, undefined, {code: 'SKILL_HEALTH_LINE_CONFLICT'}, {code: 'SKILL_HEALTH_OFF'}]) assert.equal(agentsMdRefused(error), false);
  for (const locale of ['ar', 'en']) assert.ok(healthMessages[locale].lineAgentsMd.length > 0, locale);
  assert.match(healthMessages.ar.lineAgentsMd, /المستوى 1 يبقى يعمل/);
  assert.match(healthMessages.ar.lineAgentsMd, /بدون تبليغ تلقائي/);
  assert.match(healthMessages.en.lineAgentsMd, /without automatic reporting/);
});

test('record-only removal labels describe the record and preserve the project file in both languages', () => {
  assert.match(healthMessages.en.lineRemoveRecord, /record/i);
  assert.match(healthMessages.ar.lineRemoveRecord, /سجل/);
  assert.match(healthMessages.en.lineRecordOnly, /file stays as it is/i);
  assert.match(healthMessages.ar.lineRecordOnly, /يبقى ملف المشروع كما هو/);
});
