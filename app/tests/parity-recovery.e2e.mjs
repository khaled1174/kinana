import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {existsSync, readFileSync, writeFileSync, unlinkSync} from 'node:fs';
import path from 'node:path';
import {isolatedSession} from './support/isolated-ui.mjs';
import {capture} from './support/parity-capture.mjs';

const {home,cli}=isolatedSession();
const vault=path.join(home,'SkillsBox');
const prefs=path.join(home,'.kinana','desktop.toml');
const id=name=>$('[data-testid="'+name+'"]');
describe('Mac parity fixtures for recovery and keyboard states',function(){
  this.timeout(120000);
  it('records preferences recovery, a moved router and older audit rules',async()=>{
    await id('search').waitForDisplayed();
    const original=existsSync(prefs)?readFileSync(prefs):null;
    try{
      writeFileSync(prefs,'version = 99\nvault = '+JSON.stringify(vault)+'\n');
      await browser.refresh();await id('error').waitForDisplayed();
      await capture('01-startup-preferences-error');
    }finally{if(original)writeFileSync(prefs,original);else unlinkSync(prefs);}
    execFileSync(cli,['--vault',vault,'--json','init','--install-router']);
    const meta=path.join(vault,'meta','emil-design-foundations.toml');
    const old=readFileSync(meta,'utf8');
    const legacy=old.replace(/rules_version = \d+/, 'rules_version = 1');
    assert.notEqual(old,legacy);
    writeFileSync(meta,legacy);
    await browser.refresh();await id('router-moved').waitForDisplayed();await id('audit-rules-older').waitForDisplayed();
    await capture('01-relocated-router-and-older-rules');
    await id('audit-rules-preview').click();
    await id('retry-settings-preview').waitForDisplayed();
    await capture('14-dirty-vault-retry');
    execFileSync('/usr/bin/git',['-C',vault,'add','--',meta]);
    execFileSync('/usr/bin/git',['-C',vault,'commit','-m','Historical audit fixture']);
    await id('retry-settings-preview').click();await id('audit-upgrade').waitForDisplayed();
    await capture('05-audit-upgrade-preview');await id('cancel-settings').click();
    await id('nav-vault').click();await id('search').waitForDisplayed();
    await id('search').click();await browser.keys('Tab');await capture('14-keyboard-focus');
    const sequence=await browser.execute(()=>{
      const input=document.querySelector('[data-testid="search"]');
      const events=[];
      for(const event of ['compositionstart','compositionupdate','compositionend']){
        input.addEventListener(event,e=>events.push(e.type),{once:true});
        input.dispatchEvent(new CompositionEvent(event,{bubbles:true,data:'نَصّ'}));
      }
      return events;
    });
    assert.deepEqual(sequence,['compositionstart','compositionupdate','compositionend']);
    await id('search').setValue('نَصّ Sample');
    assert.equal(await id('search').getValue(),'نَصّ Sample');
    await capture('14-arabic-mixed-input');
    await id('search').setValue('');
    await id('toggle-filters').click();await id('filter-audit').click();
    await $('[role=listbox][data-state=open]').waitForDisplayed();
    await capture('14-open-select',async()=>{
      // A language or size change may close the menu, and that close can land
      // after a check that saw it open. Start every view from a closed menu,
      // open it with one click, and require it to stay open across reads.
      if (await $('[role=listbox]').isExisting()) await browser.keys('Escape');
      await $('[role=listbox]').waitForExist({reverse:true});
      await id('filter-audit').click();
      let open=0;
      await browser.waitUntil(async()=>(open=await $('[role=listbox][data-state=open]').isDisplayed()?open+1:0)>=3,
        {timeout:10000,interval:200,timeoutMsg:'The audit select did not stay open'});
      await id('filter-audit-risky').waitForDisplayed();
    });
    await browser.keys('Escape');
  });
});
