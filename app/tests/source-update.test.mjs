import {test} from 'node:test';
import assert from 'node:assert/strict';
import {sourceUpdateGate, sourceUpdateBlockedText} from '../src/lib/source-update.ts';
import {sourceMessages} from '../src/source-i18n.ts';

// 0.10 item 9 (N2, owner 2026-12-08): the source update window takes the
// box and the reason from the built copy, what the gate reads at
// confirmation, and stops the confirmation, with its reason before the box,
// when it would be refused whatever is ticked (the way of decision أ, 0.9).
const audit = level => ({level, rules_version: 6, findings: [], details: []});
const report = over => ({
  changed: true, new_audit: audit('clean'), built_audit: audit('clean'), risk_approval_required: false,
  approvable: true, reason_code: null, linked_projects: [], preview_token: 'u1.x', ...over,
});

test('a clean source with a risky built copy shows the box and waits for it', () => {
  const risky = report({built_audit: audit('risky'), risk_approval_required: true});
  const before = sourceUpdateGate(risky, false);
  assert.equal(before.box, true);
  assert.equal(before.builtRisky, true);
  assert.equal(before.blocked, null);
  assert.equal(before.canConfirm, false);
  assert.equal(sourceUpdateGate(risky, true).canConfirm, true);
});

test('a clean update needs no box; a risky source still does', () => {
  assert.deepEqual(sourceUpdateGate(report({}), false), {box: false, builtRisky: false, blocked: null, canConfirm: true});
  const source = sourceUpdateGate(report({new_audit: audit('risky'), built_audit: audit('risky'), risk_approval_required: true}), false);
  assert.equal(source.box, true);
  assert.equal(source.builtRisky, false);
  assert.equal(source.canConfirm, false);
  assert.equal(sourceUpdateGate(report({changed: false}), false).canConfirm, false);
});

test('an update refused whatever is ticked: the box shows, the confirmation stays off, the projects are named', () => {
  const blocked = report({new_audit: audit('risky'), built_audit: audit('risky'), risk_approval_required: true, approvable: false, reason_code: 'RISKY_STAGE_EXPOSED', linked_projects: ['/w/app', '/w/app', '/x/site'], preview_token: ''});
  const gate = sourceUpdateGate(blocked, true);
  assert.equal(gate.box, true);
  assert.equal(gate.canConfirm, false);
  assert.deepEqual(gate.blocked, {reason: 'RISKY_STAGE_EXPOSED', names: ['app', 'site']});
  assert.match(sourceUpdateBlockedText(gate.blocked, 'ar'), /app، site/);
  assert.match(sourceUpdateBlockedText(gate.blocked, 'en'), /enabled by link in: app, site/);
  assert.match(sourceUpdateBlockedText({reason: 'RISKY_STAGE_EXPOSED', names: []}, 'en'), /agent's skills folder/);
});

test('the source update texts are the same keys in both languages', () => {
  assert.deepEqual(Object.keys(sourceMessages.ar).sort(), Object.keys(sourceMessages.en).sort());
  for (const key of ['builtAudit', 'builtAuditNote', 'builtRisky', 'blocked']) assert.ok(sourceMessages.ar[key] && sourceMessages.en[key], key);
});
