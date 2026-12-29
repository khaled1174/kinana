// 0.8 phase 1 (KIN-28, owner decision 2026-12-04): projects on network
// volumes in the app. The mode starts as copy there, the consent panel comes
// before the first preview, a link carries a warning, and the new codes
// read in both languages.
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {activationMode, followProjectJob, needsConsent, linkWarning, projectCloseAction} from '../src/lib/network-project.ts';
import {reasonText, errorDetail} from '../src/reasons.ts';
import {projectMessages} from '../src/project-i18n.ts';

const local={project:'/Users/owner/p',network:false,volume:null,consented:false,changed:false,dry_run:false};
const share={project:'/Volumes/share/p',network:true,volume:'smbfs',consented:false,changed:false,dry_run:false};
const consented={...share,consented:true};

test('link is the default only after a local project and vault are confirmed', () => {
  assert.equal(activationMode(local), 'link');
  assert.equal(activationMode(share), 'copy');
  assert.equal(activationMode(consented), 'copy');
  assert.equal(activationMode({...local, vault_copy_only:true}), 'copy');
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

test('a delayed network check cannot switch a copy preview to link after consent', () => {
  assert.equal(activationMode(null), 'copy');
  assert.equal(activationMode(consented), 'copy');
});

test('an explicit mode survives lookup and consent unless the vault requires copying', () => {
  assert.equal(activationMode(null, 'link'), 'link');
  assert.equal(activationMode(consented, 'link'), 'link');
  assert.equal(activationMode(local, 'copy'), 'copy');
  assert.equal(activationMode({...consented, vault_copy_only:true}, 'link'), 'copy');
});

test('closing is blocked until start responds and while the project is committing', () => {
  assert.equal(projectCloseAction('idle'), 'close');
  assert.equal(projectCloseAction('starting'), 'blocked');
  assert.equal(projectCloseAction('running'), 'cancel');
  assert.equal(projectCloseAction('committing'), 'blocked');
});

const planning = {done:false, committing:false, error:null};
const committed = {done:true, committing:true, error:null};
const cancelled = {done:true, committing:false, error:{code:'PROJECT_CANCELLED'}};
const failed = {done:true, committing:false, error:{code:'IO_ERROR'}};

for (const outcome of [committed, cancelled, failed]) {
  test(`a cancel racing the project result follows the actual outcome ${outcome.error?.code??'success'}`, async () => {
    let status = planning;
    const calls = [];
    const result = await followProjectJob({
      status: async () => { calls.push('status'); return status; },
      cancel: async (clearFinished = true) => {
        calls.push(clearFinished?'clear':'cancel');
        if (!clearFinished) status = outcome;
        return outcome===cancelled || clearFinished;
      },
    }, {
      active: () => true,
      cancelRequested: () => true,
      onCommitting: () => {},
      onCancelError: assert.fail,
      wait: async () => {},
    });
    assert.equal(result, outcome);
    assert.deepEqual(calls, ['status', 'cancel', 'status', 'clear']);
  });
}

test('a request to close during publication still follows the job to its result', async () => {
  let status = {...planning, committing:true};
  const calls = [];
  const result = await followProjectJob({
    status: async () => status,
    cancel: async (clearFinished = true) => {calls.push(clearFinished); return true;},
  }, {
    active: () => true,
    cancelRequested: () => true,
    onCommitting: committing => assert.equal(committing, true),
    onCancelError: assert.fail,
    wait: async () => {status = committed;},
  });
  assert.equal(result, committed);
  assert.deepEqual(calls, [true]);
});

test('a failed cancel waits for a new user request and the second attempt can succeed', async () => {
  const calls = [];
  let requested = true;
  let polls = 0;
  const result = await followProjectJob({
    status: async () => ++polls === 5 ? cancelled : planning,
    cancel: async (clearFinished = true) => {
      calls.push([polls, clearFinished]);
      if (polls === 1) throw new Error('busy');
      return true;
    },
  }, {
    active: () => true,
    cancelRequested: () => requested,
    onCommitting: () => {},
    onCancelError: error => {
      assert.equal(error.message, 'busy');
      requested = false;
    },
    wait: async () => { if (polls === 2) requested = true; },
  });
  assert.equal(result, cancelled);
  assert.deepEqual(calls, [[1, false], [3, false], [5, true]]);
});
