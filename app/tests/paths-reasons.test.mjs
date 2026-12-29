import assert from 'node:assert/strict';
import {test} from 'node:test';
import {displayPath} from '../src/lib/paths.ts';
import {errorText,reasonText,errorDetail} from '../src/reasons.ts';
test('paths use project-relative and home-relative forms without matching sibling prefixes',()=>{
 const home='/Users/owner',project=home+'/مشروع عربي';assert.equal(displayPath(project+'/.claude/skills/مهارة',home,project),'.claude/skills/مهارة');assert.equal(displayPath(project,home,project),'.');assert.equal(displayPath(home+'/SkillsBox',home),'~/SkillsBox');assert.equal(displayPath('/Users/owner-other/file',home),'/Users/owner-other/file');assert.equal(displayPath(home+'/مشروع عربي آخر/file',home,project),'~/مشروع عربي آخر/file');assert.equal(displayPath('C:\\Users\\me\\work\\a','C:\\Users\\me','C:\\Users\\me\\work'),'a');
});
test('unknown and known reason codes never expose the English core message in Arabic',()=>{
 const message='ENGLISH_CORE_MESSAGE_MUST_NOT_APPEAR';const error={code:'NEW_FUTURE_ERROR',reason_code:'NEW_FUTURE_REASON',message};assert.ok(!errorText(error,'ar').includes(message));assert.match(errorText(error,'ar'),/[\u0600-\u06ff]/);assert.match(errorText({code:'IO_ERROR',reason_code:'IO_PERMISSION_DENIED',message},'ar'),/صلاحيات/);assert.match(reasonText('AUDIT_INSTRUCTION_OVERRIDE_WEAK','ar'),/مبهم/);assert.match(reasonText('AUDIT_NETWORK_STRONG','ar'),/فعلي/);
});

test('vault location warnings are translated without dropping the warning or local alternative',()=>{
 for(const code of ['VAULT_LOCATION_DOCUMENTS','VAULT_LOCATION_DESKTOP','VAULT_LOCATION_ICLOUD']){
  assert.match(reasonText(code,'ar'),/تنبيه/);assert.match(reasonText(code,'en'),/Warning/);
  assert.match(reasonText(code,'ar'),/KinanaVault/);assert.match(reasonText(code,'en'),/KinanaVault/);
 }
});

test("names and path labels use visible Unicode escapes, preserving normal Arabic",async()=>{
 const {visibleName}=await import("../src/lib/paths.ts");
 assert.equal(visibleName("مراجعة الواجهة"),"مراجعة الواجهة");
 for(const cp of [0x202e,0x200b,0x2060,0x600,0x1680,0x115f,0xfe0f,0xe0041]){
   assert.equal(visibleName("م"+String.fromCodePoint(cp)+"م"),"م\\u{"+cp.toString(16)+"}م");
 }
 assert.equal(visibleName(" a\\b "), "\\u{20}a\\\\b\\u{20}");
});

test("bundle editor propagates member-load failures and rejects another vault on retry",async()=>{
 const {loadBundleSkills}=await import("../src/lib/bundle-skills.ts");
 const wanted="/vault/one";
 await assert.rejects(loadBundleSkills(wanted,async()=>{throw new Error("catalog unavailable");}),/catalog unavailable/);
 await assert.rejects(loadBundleSkills(wanted,async()=>({vault:"/vault/two",items:[]})),e=>e.code==="VAULT_CHANGED");
 assert.deepEqual(await loadBundleSkills(wanted,async()=>({vault:wanted,items:[{skill:{id:"member"}}]})),[{id:"member"}]);
});

test("0.3 stop codes are translated, and only a missing Claude says keywords were used",()=>{
 // Owner, 2026-11-18: a failing Claude stops or moves to Pi; it never becomes keywords.
 for(const code of ['AGENT_CLAUDE_UNAVAILABLE','AGENT_AUTO_UNAVAILABLE','AGENT_PI_UNAVAILABLE','AGENT_CODEX_UNSUPPORTED']){
  assert.match(reasonText(code,'ar'),/[؀-ۿ]/);assert.doesNotMatch(reasonText(code,'en'),/unknown/i);
 }
 for(const code of ['AGENT_TOOLS_NOT_ISOLATED','AGENT_CAPABILITY_UNPROVEN','AGENT_EXIT_FAILED','AGENT_TIMEOUT','INVALID_AGENT_PROPOSAL']){
  assert.doesNotMatch(reasonText(code,'ar'),/الكلمات المفتاحية/);assert.doesNotMatch(reasonText(code,'en'),/keyword/i);
 }
 // Formal Arabic for the Codex refusal (no colloquial forms).
 assert.doesNotMatch(reasonText('AGENT_CODEX_UNSUPPORTED','ar'),/ما نقدر|إنه ما/);
 assert.match(reasonText('AGENT_CODEX_UNSUPPORTED','ar'),/لا تستطيع/);
});

test("Pi's model stop has a translated text that names Pi's settings, not Claude",()=>{
 // Owner, 2026-11-19, live test report, item 1d.
 assert.match(reasonText('AGENT_MODEL_UNAVAILABLE','ar'),/[؀-ۿ]/);
 assert.match(reasonText('AGENT_MODEL_UNAVAILABLE','en'),/Pi settings/);
 assert.doesNotMatch(reasonText('AGENT_MODEL_UNAVAILABLE','en'),/Claude Code/);
});

test("Pi's connection stop and its extra instructions file have their own translated texts",()=>{
 // Owner, 2026-11-19, items 3 and 4.
 for(const code of ['AGENT_CONNECTION_FAILED','PI_APPEND_SYSTEM_FILE']){
  assert.match(reasonText(code,'ar'),/[؀-ۿ]/);assert.notEqual(reasonText(code,'en'),code);
  assert.doesNotMatch(reasonText(code,'ar'),/الكلمات المفتاحية/);assert.doesNotMatch(reasonText(code,'en'),/keyword/i);
 }
 assert.doesNotMatch(reasonText('AGENT_CONNECTION_FAILED','en'),/tool/i);
 // It says what blocks Pi and how to get past it.
 assert.match(reasonText('PI_APPEND_SYSTEM_FILE','en'),/APPEND_SYSTEM\.md.*Rename or move/s);
 assert.match(reasonText('PI_APPEND_SYSTEM_FILE','ar'),/APPEND_SYSTEM\.md.*غيّر اسم الملف أو انقله/s);
});

test('source updates explain why a local Git directory is preserved',()=>{
 for (const language of ['ar','en']) assert.match(reasonText('SOURCE_UPDATE_LOCAL_GIT',language),/\.git/);
});

test('the path form, not a backslash inside a name, decides the separator',()=>{
 const home='/Users/owner';
 assert.equal(displayPath(home+'/a\\b/project',home),'~/a\\b/project');
 assert.equal(displayPath(home+'/work/a\\b',home,home+'/work'),'a\\b');
 assert.equal(displayPath('C:\\Users\\me\\docs','C:\\Users\\me'),'~\\docs');
 assert.equal(displayPath('\\\\server\\share\\me\\x','\\\\server\\share\\me'),'~\\x');
});

// N3 (owner, 2026-12-02): AGENT_OUTPUT_LIMIT said "Claude" even when Pi ran.
test('the output-limit reason names the agent that ran',async()=>{
 const reasons=await import('../src/reasons.ts');
 assert.equal(typeof reasons.agentReasonText,'function');
 for(const [agent,name,other] of [['pi','Pi','Claude'],['claude','Claude','Pi']]){
  for(const locale of ['ar','en']){
   const text=reasons.agentReasonText('AGENT_OUTPUT_LIMIT',agent,locale);
   assert.ok(text.includes(name)&&!text.includes(other),`${agent} ${locale}: ${text}`);
  }
 }
 assert.equal(reasons.agentReasonText('AGENT_TIMEOUT','claude','ar'),reasonText('AGENT_TIMEOUT','ar'));
 // Where a skipped skill's reason is shown with its agent, Pi's text is used.
 const {readFileSync}=await import('node:fs');
 const source=name=>readFileSync(new URL(`../src/components/${name}`,import.meta.url),'utf8');
 assert.match(source('ClassifyDialog.tsx'),/agentReason\(code, "pi"/);
 assert.match(source('SkillDetails.tsx'),/agentReasonText\(data\.skipped_classification\.reason_code,data\.skipped_classification\.agent/);
});

test("a refused second undo after a failed refresh has its own text (0.7 item 25)",()=>{
 assert.match(reasonText('UNDO_REFRESH_INCOMPLETE','ar'),/kinana build/);assert.match(reasonText('UNDO_REFRESH_INCOMPLETE','ar'),/لم يتغير شيء/);
 assert.match(reasonText('UNDO_REFRESH_INCOMPLETE','en'),/doctor --rebuild-index/);
});

test("an unsupported operation or a network disk keeps its technical details (0.7 item 32)",()=>{
 const message='fsync (F_FULLFSYNC) failed for /Volumes/share/project/.claude/skills/.skillsbox-activation-1-2/new: Operation not supported (os error 45)';
 const unsupported={code:'IO_ERROR',reason_code:'IO_UNSUPPORTED',message};
 assert.doesNotMatch(errorText(unsupported,'ar'),/صلاحيات/);assert.match(errorText(unsupported,'ar'),/قرص محلي/);
 assert.equal(errorDetail(unsupported),message);
 const network={code:'NETWORK_VOLUME_UNSUPPORTED',reason_code:'NETWORK_VOLUME_UNSUPPORTED',message:'/Volumes/share/project is on a network volume (smbfs)'};
 assert.match(errorText(network,'ar'),/قرص شبكة/);assert.match(errorText(network,'en'),/Nothing was written/);assert.equal(errorDetail(network),network.message);
 for(const locale of ['ar','en']) assert.match(errorText(network,locale),/~\/KinanaVault/);
 assert.equal(errorDetail({code:'IO_ERROR',reason_code:'IO_PERMISSION_DENIED',message:'x'}),null,'other errors keep only their translated text');
});

test('Pi settings errors identify the required field in both languages',()=>{
 for(const [code,ar,en] of [
  ['PI_PROVIDER_REQUIRED',/مزوّد Pi/,/Pi provider/],
  ['PI_MODEL_REQUIRED',/موديل Pi/,/Pi model/],
 ]){
  const error={code:'INVALID_PI_SETTINGS',reason_code:code,message:'English detail'};
  assert.match(errorText(error,'ar'),ar);
  assert.match(errorText(error,'en'),en);
  assert.equal(errorDetail(error),null);
 }
});

test('X3 (0.8): the refused-remote reason suggests %40 for an @ in the path, in both languages',()=>{
 for(const locale of ['ar','en']){const text=reasonText('REMOTE_CREDENTIALS_REJECTED',locale);assert.match(text,/%40/);assert.match(text,/@/);}
 assert.match(reasonText('REMOTE_CREDENTIALS_REJECTED','ar'),/[\u0600-\u06ff]/);
});

test("GitHub fetch limits have their own texts naming the owner's numbers (0.11 item 1)",()=>{
 const numbers={SOURCE_DOWNLOAD_TOO_LARGE:/128 MiB/,SOURCE_CHECKOUT_TOO_LARGE:/256 MiB/,SOURCE_TOO_MANY_FILES:/10,000/,SOURCE_FETCH_TIMEOUT:/120/};
 for(const [code,number] of Object.entries(numbers)){
  assert.match(reasonText(code,'ar'),/[؀-ۿ]/);assert.match(reasonText(code,'ar'),number);
  assert.match(reasonText(code,'en'),number);assert.doesNotMatch(reasonText(code,'en'),/unknown notice/);
 }
});

test("sec1-3 (0.11): a too-deep path has its own text naming 64 and 1024, and the entry limit counts folders",()=>{
 for(const locale of ['ar','en']){const text=reasonText('SOURCE_PATH_TOO_DEEP',locale);assert.match(text,/64/);assert.match(text,/1024/);assert.doesNotMatch(text,/unknown notice/);}
 assert.match(reasonText('SOURCE_PATH_TOO_DEEP','ar'),/[؀-ۿ]/);
 assert.match(reasonText('SOURCE_TOO_MANY_FILES','ar'),/مجلد/);assert.match(reasonText('SOURCE_TOO_MANY_FILES','en'),/folders/);
});

test("GitHub link refusals have their own texts, and a ref with a slash suggests the commit SHA (0.11 item 3)",()=>{
 for(const code of ['INVALID_SOURCE_URL','SOURCE_REF_HAS_SLASH','SOURCE_REF_NOT_FOUND']){
  assert.match(reasonText(code,'ar'),/[؀-ۿ]/);assert.doesNotMatch(reasonText(code,'en'),/unknown notice/);
 }
 for(const code of ['SOURCE_REF_HAS_SLASH','SOURCE_REF_NOT_FOUND']){
  assert.match(reasonText(code,'ar'),/SHA/);assert.match(reasonText(code,'en'),/commit SHA/);
 }
 assert.match(reasonText('INVALID_SOURCE_URL','en'),/blob\/.*SKILL\.md/);
});

test("a Git LFS pointer in the preview has its own notice (0.11 item 6)",()=>{
 assert.match(reasonText('SOURCE_LFS_POINTER','ar'),/LFS/);assert.match(reasonText('SOURCE_LFS_POINTER','ar'),/[؀-ۿ]/);
 assert.match(reasonText('SOURCE_LFS_POINTER','en'),/Git LFS/);assert.notEqual(reasonText('SOURCE_LFS_POINTER','en'),reasonText('SOURCE_INSPECTION_NOTICE','en'));
});
