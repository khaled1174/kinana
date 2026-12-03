import {test} from 'node:test';
import assert from 'node:assert/strict';
import {planScan,scanSelection,emptyChoice,selectScanFolder} from '../src/lib/scan-plan.ts';
const audit=(level='clean')=>({level,findings:[],rules_version:1,details:[]});
const item=(path,status,name,hash,id=null,level)=>({id,name,path,status,content_hash:hash,audit:audit(level),selected:true,error:null});
// The owner's first run in small: new, a duplicate of a new skill, a duplicate of a vault skill,
// a name found twice with different contents, a drift from the vault's copy, and an invalid folder.
const report={source:'scan',dry_run:true,requires_preparation:false,imported:[],duplicates:[],variants:[],committed:false,warnings:[],items:[
 item('/a/color','new','emil-color','h1','emil-color'),
 item('/b/color','duplicate','emil-color','h1','emil-color'),
 item('/a/perf','new','perf','h2','perf',"risky"),
 item('/a/design','new','design','h3','design'),
 item('/b/design','variant','design','h4'),
 item('/c/design','duplicate','design','h3','design'),
 item('/a/owned','duplicate','owned','h5','owned'),
 item('/b/owned','variant','owned','h6','owned'),
 {...item('/a/broken','broken',null,null),error:'Missing name'},
]};
test('only new skills are selected; versions wait for a choice; duplicates follow their original',()=>{
 const plan=planScan(report);
 assert.deepEqual(plan.fresh.map(i=>i.path),['/a/color','/a/perf']);
 assert.deepEqual(plan.conflicts.map(c=>[c.name,c.versions.map(v=>v.items.map(i=>i.path))]),[['design',[['/a/design','/c/design'],['/b/design']]]]);
 assert.deepEqual(plan.duplicates.map(i=>i.path),['/b/color','/a/owned']);
 assert.deepEqual(plan.drifted.map(i=>i.path),['/b/owned']);
 assert.deepEqual(plan.broken.map(i=>i.path),['/a/broken']);
 const s=scanSelection(plan,emptyChoice());
 assert.deepEqual(s.select,['/a/color','/a/perf','/b/color','/a/owned']);
 assert.deepEqual(s.primary,[]);
 assert.equal(s.added,2);assert.equal(s.locations,2);assert.equal(s.risky,1);
});
test('a chosen primary sends every version of its name; clearing a new skill drops its duplicates',()=>{
 const plan=planScan(report);
 const s=scanSelection(plan,{unchecked:['/a/color'],primary:{design:'/b/design'},drift:['/b/owned']});
 assert.deepEqual(s.select,['/a/perf','/a/owned','/a/design','/c/design','/b/design','/b/owned']);
 assert.deepEqual(s.primary,['/b/design']);
 assert.equal(s.added,2);assert.equal(s.locations,4);
 // A remembered primary that the new scan no longer has is not sent.
 assert.deepEqual(scanSelection(plan,{...emptyChoice(),primary:{design:'/gone'}}).primary,[]);
});

test('folder selection restores eligible new copies and includes drift without resolving a conflicting name',()=>{
 const plan=planScan(report);
 const before={unchecked:['/a/perf','/a/color'],primary:{},drift:[]};
 const newCopies=selectScanFolder(plan,before,'/a');
 assert.deepEqual(scanSelection(plan,newCopies).primary,[]);
 assert.equal(scanSelection(plan,newCopies).risky,1);
 const more=selectScanFolder(plan,newCopies,'/b');
 assert.ok(scanSelection(plan,more).select.includes('/b/owned'));
 assert.ok(!scanSelection(plan,more).select.includes('/b/design'));
 assert.deepEqual(selectScanFolder(plan,more,'/b'),more);
});

test('a copy\'s folder follows the separator of its path form',async()=>{
 const {scanFolder}=await import('../src/lib/scan-plan.ts');
 assert.equal(scanFolder({path:'/a/color'}),'/a');
 assert.equal(scanFolder({path:'/top'}),'/');
 assert.equal(scanFolder({path:'/Users/me/a\\b/color'}),'/Users/me/a\\b');
 assert.equal(scanFolder({path:'C:\\Users\\me\\skills\\color'}),'C:\\Users\\me\\skills');
 assert.equal(scanFolder({path:'C:/Users/me/skills\\color'}),'C:/Users/me/skills');
 assert.equal(scanFolder({path:'\\\\server\\share\\skills\\color'}),'\\\\server\\share\\skills');
});

// Cross-review of 38: a copy directly under a Windows drive or UNC share root.
test('xr hole 38: a copy at a Windows root keeps the root as its folder',async()=>{
 const {scanFolder}=await import('../src/lib/scan-plan.ts');
 assert.equal(scanFolder({path:'C:\\color'}),'C:\\');
 assert.equal(scanFolder({path:'C:/color'}),'C:/');
});

// XR round 2 (38): a verbatim (extended-length) drive path, which windowsPath
// accepts through its "\\" start, at the drive root.
test('xr2 38: a copy at the root of a verbatim drive path keeps the root',async()=>{
 const {scanFolder}=await import('../src/lib/scan-plan.ts');
 assert.equal(scanFolder({path:'\\\\?\\C:\\color'}),'\\\\?\\C:\\');
 assert.equal(scanFolder({path:'\\\\.\\C:\\color'}),'\\\\.\\C:\\');
 assert.equal(scanFolder({path:'\\\\?\\C:\\x\\color'}),'\\\\?\\C:\\x');
});

// XR round 3 (38) hole: a verbatim volume GUID path, which windowsPath
// accepts through its "\\" start; "\\?\Volume{...}" without the trailing
// backslash names the volume device, its root folder is "\\?\Volume{...}\".
test('xr3 38: a copy at the root of a verbatim volume path keeps the root',async()=>{
 const {scanFolder}=await import('../src/lib/scan-plan.ts');
 const volume='\\\\?\\Volume{01234567-89ab-cdef-0123-456789abcdef}';
 assert.equal(scanFolder({path:volume+'\\color'}),volume+'\\');
});
