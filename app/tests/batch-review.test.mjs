import { test } from "node:test";
import assert from "node:assert/strict";
import { BATCH_REVIEW_LIMIT, matchesShown, selectAll, selectable, toggle } from "../src/lib/batch-review.ts";
const shown=[{id:"a",name:"a",current:"old a",proposed:"new a",source_changed:false},{id:"b",name:"b",current:"old b",proposed:"new b",source_changed:true},{id:"c",name:"c",current:"old c",proposed:"new c",source_changed:false}];
const preview=(items)=>({decision:"accept",items,preview_token:"r1.x",requires_confirmation:true,dry_run:true,committed:false});
test("a proposal for the previous source is never selectable",()=>{assert.deepEqual(selectable(shown),["a","c"]);});
test("toggle keeps the order of selection and never duplicates",()=>{let s=toggle([],"c",true);s=toggle(s,"a",true);s=toggle(s,"a",true);assert.deepEqual(s,["c","a"]);assert.deepEqual(toggle(s,"c",false),["a"]);});
test("the fresh preview must show exactly the texts that were read",()=>{
  const same=preview([{id:"c",original:"",current:"old c",proposed:"new c",active:"original"},{id:"a",original:"",current:"old a",proposed:"new a",active:"original"}]);
  assert.equal(matchesShown(shown,same,["c","a"]),true);
  const changed=preview([{id:"c",original:"",current:"old c",proposed:"newer c",active:"original"},{id:"a",original:"",current:"old a",proposed:"new a",active:"original"}]);
  assert.equal(matchesShown(shown,changed,["c","a"]),false);
  assert.equal(matchesShown(shown,same,["a","c"]),false);
  assert.equal(matchesShown(shown,preview([same.items[0]]),["c","a"]),false);
  const blocked=preview([{id:"b",original:"",current:"old b",proposed:"new b",active:"original"}]);
  assert.equal(matchesShown(shown,blocked,["b"]),false);
});
// 39 (owner, 2026-12-02): core accepts at most 200 descriptions in one batch
// (BATCH_REVIEW_LIMIT in crates/core/src/review.rs); the window never selects more.
test("select all takes the first 200 and a 201st skill cannot be added",()=>{
  const many=Array.from({length:201},(_,i)=>({id:`s${String(i).padStart(3,"0")}`,name:"",current:"",proposed:"",source_changed:false}));
  assert.equal(BATCH_REVIEW_LIMIT,200);
  const all=selectAll([{...many[0],id:"blocked",source_changed:true},...many]);
  assert.equal(all.length,200);
  assert.deepEqual(all,many.slice(0,200).map(item=>item.id));
  assert.deepEqual(toggle(all,"s200",true),all);
  assert.deepEqual(toggle(all,"s000",false),all.slice(1));
  assert.deepEqual(toggle(all.slice(1),"s200",true),[...all.slice(1),"s200"]);
});
