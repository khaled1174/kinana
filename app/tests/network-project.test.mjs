// 0.8 phase 1 (KIN-28, owner decision 2026-12-04): projects on network
// volumes in the app. The mode starts as copy there, the consent panel comes
// before the first preview, a link carries a warning, and the new codes
// read in both languages.
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {defaultMode, needsConsent, linkWarning} from '../src/lib/network-project.ts';
import {reasonText, errorDetail} from '../src/reasons.ts';
import {projectMessages} from '../src/project-i18n.ts';

const local={project:'/Users/owner/p',network:false,volume:null,consented:false,changed:false,dry_run:false};
const share={project:'/Volumes/share/p',network:true,volume:'smbfs',consented:false,changed:false,dry_run:false};
const consented={...share,consented:true};

test('copy is the default mode on a network project, link elsewhere and before the status loads', () => {
  assert.equal(defaultMode(null), 'link');
  assert.equal(defaultMode(local), 'link');
  assert.equal(defaultMode(share), 'copy');
  assert.equal(defaultMode(consented), 'copy');
});

test('the consent panel shows for a network project without consent, or when the engine asks for it', () => {
  assert.equal(needsConsent(null), false);
  assert.equal(needsConsent(local), false);
  assert.equal(needsConsent(share), true);
  assert.equal(needsConsent(consented), false);
  assert.equal(needsConsent(consented, {code:'NETWORK_PROJECT_CONSENT_REQUIRED',message:'x'}), true);
  assert.equal(needsConsent(local, {code:'IO_ERROR',message:'x'}), false);
});

test('a link on a network project carries the warning; a copy and a local project do not', () => {
  assert.equal(linkWarning(share, 'link'), true);
  assert.equal(linkWarning(consented, 'link'), true);
  assert.equal(linkWarning(consented, 'copy'), false);
  assert.equal(linkWarning(local, 'link'), false);
  assert.equal(linkWarning(null, 'link'), false);
});

test('the new codes read in both languages and the vault refusal names the vault only', () => {
  const fallback = reasonText('NO_SUCH_CODE_EVER', 'ar');
  for (const code of ['NETWORK_PROJECT_CONSENT_REQUIRED', 'IO_VERIFY_MISMATCH']) {
    assert.notEqual(reasonText(code, 'ar'), fallback, code);
    assert.match(reasonText(code, 'ar'), /[؀-ۿ]/, code);
    assert.doesNotMatch(reasonText(code, 'en'), /[؀-ۿ]/, code);
  }
  assert.match(reasonText('NETWORK_PROJECT_CONSENT_REQUIRED', 'ar'), /موافقت/);
  assert.match(reasonText('NETWORK_PROJECT_CONSENT_REQUIRED', 'en'), /consent/i);
  assert.match(reasonText('IO_VERIFY_MISMATCH', 'en'), /read back/);
  const verify = {code:'IO_ERROR', reason_code:'IO_VERIFY_MISMATCH', message:'verify (re-read) failed for /Volumes/share/p/.claude/skills/a'};
  assert.equal(errorDetail(verify), verify.message, 'the operation and the path stay visible');
  assert.match(reasonText('NETWORK_VOLUME_UNSUPPORTED', 'ar'), /المخزن/);
  assert.doesNotMatch(reasonText('NETWORK_VOLUME_UNSUPPORTED', 'ar'), /المشروع/);
  assert.match(reasonText('NETWORK_VOLUME_UNSUPPORTED', 'en'), /vault/);
  assert.doesNotMatch(reasonText('NETWORK_VOLUME_UNSUPPORTED', 'en'), /project/);
});

test('every network text exists in Arabic and English', () => {
  const keys = ['networkTitle','networkBody','networkAccept','networkConsented','networkRevoke','networkLinkWarning','networkVolume'];
  for (const key of keys) {
    assert.ok(projectMessages.ar[key], `ar ${key}`);
    assert.ok(projectMessages.en[key], `en ${key}`);
    assert.match(projectMessages.ar[key], /[؀-ۿ]/, `ar ${key}`);
  }
});
