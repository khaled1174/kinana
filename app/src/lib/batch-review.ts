import type { BatchReview, PendingDescription } from "../bridge";
// 39 (owner, 2026-12-02): core accepts at most this many descriptions in one
// batch (BATCH_REVIEW_LIMIT in crates/core/src/review.rs), so the window never
// selects more.
export const BATCH_REVIEW_LIMIT = 200;
// Only proposals made for the current source can join a batch; the others are reviewed alone.
export function selectable(items:PendingDescription[]):string[] {return items.filter(item=>!item.source_changed).map(item=>item.id);}
// «تحديد الكل»: the selectable proposals in list order, up to the limit.
export function selectAll(items:PendingDescription[]):string[] {return selectable(items).slice(0,BATCH_REVIEW_LIMIT);}
// The batch is accepted only if the fresh preview shows exactly the texts the user read.
export function matchesShown(shown:PendingDescription[], preview:BatchReview, selected:string[]):boolean {
  if(preview.items.length!==selected.length)return false;
  const byId=new Map(shown.map(item=>[item.id,item]));
  return preview.items.every((item,i)=>{const seen=byId.get(item.id);return item.id===selected[i]&&!!seen&&!seen.source_changed&&seen.proposed===item.proposed&&seen.current===item.current;});
}
// A full selection takes no more skills; removing one makes room again.
export function toggle(selected:string[], id:string, on:boolean):string[] {return on?(selected.includes(id)||selected.length>=BATCH_REVIEW_LIMIT?selected:[...selected,id]):selected.filter(value=>value!==id);}
