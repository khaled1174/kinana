import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {readFileSync,writeFileSync} from 'node:fs';
import path from 'node:path';
import {isolatedSession} from './support/isolated-ui.mjs';
import {capture} from './support/parity-capture.mjs';

const {home,cli}=isolatedSession();
const vault=path.join(home,'SkillsBox');
const skill='emil-design-foundations';
const metadata=path.join(vault,'meta',skill+'.toml');
const id=name=>$('[data-testid="'+name+'"]');
function saveFixture(text){
  writeFileSync(metadata,text);
  execFileSync('/usr/bin/git',['-C',vault,'add','--',metadata]);
  execFileSync('/usr/bin/git',['-C',vault,'commit','-m','Synthetic proposal version']);
}
describe('Visual states of proposal review',function(){
  this.timeout(120000);
  it('records a stale preview, a changed source and the empty review dialog',async()=>{
    const old=readFileSync(metadata,'utf8');
    await id('open-batch-review').waitForClickable();await id('open-batch-review').click();
    await id('batch-select-'+skill).waitForClickable();await id('batch-select-'+skill).click();
    await id('batch-accept').click();await id('batch-confirm').waitForDisplayed();
    const changed=old.replace(/(\[proposal\][\s\S]*?improved_description = )[^\n]+/,'$1"New synthetic proposal text."');
    assert.notEqual(changed,old);saveFixture(changed);
    await id('batch-confirm').click();await id('batch-review-stale').waitForDisplayed();
    await capture('08-stale-preview');
    await browser.keys('Escape');await id('batch-review').waitForExist({reverse:true});
    saveFixture('proposal_source_changed = true\n'+changed);
    await id('open-batch-review').click();
    await $('[data-blocked=true]').waitForDisplayed();
    assert.equal(await id('batch-select-'+skill).isEnabled(),false);
    await capture('08-source-changed');
    const diff=await $('[data-blocked=true] [data-testid="toggle-description-diff"]');
    await diff.click();await capture('08-word-diff');
    await browser.keys('Escape');await id('batch-review').waitForExist({reverse:true});
    execFileSync(cli,['--vault',vault,'review',skill,'--reject']);
    await id('open-batch-review').click();await id('batch-review').$('[data-slot=empty]').waitForDisplayed();
    await capture('08-empty');
  });
});
