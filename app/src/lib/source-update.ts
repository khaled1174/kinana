// 0.10 item 9 (N2, owner 2026-12-08): what the source update window shows
// before its confirmation, from the built copy the gate reads (S6), the way
// of decision أ in 0.9: the reason before the box, the box shown, and the
// confirmation off when it would be refused whatever is ticked.
import type {SourceUpdateReport} from "../bridge.ts";
import {linkedProjectNames} from "./improvement.ts";

export type SourceUpdateBlock={reason:string;names:string[]};
export type SourceUpdateGate={
 /** The «I approve the high-risk version» box: the new source or its built copy is risky. */
 box:boolean;
 /** The built copy is risky while the new source is not: say so before the box. */
 builtRisky:boolean;
 /** Refused whatever is ticked (RISKY_STAGE_EXPOSED), with the linking projects. */
 blocked:SourceUpdateBlock|null;
 canConfirm:boolean;
};

type GateInput=Pick<SourceUpdateReport,"changed"|"new_audit"|"built_audit"|"risk_approval_required"|"approvable"|"reason_code"|"linked_projects">;

export function sourceUpdateGate(report:GateInput,allowRisky:boolean):SourceUpdateGate{
 const builtLevel=report.built_audit?.level;
 const box=report.risk_approval_required===true||report.new_audit.level==="risky"||builtLevel==="risky";
 const blocked=report.approvable===false?{reason:report.reason_code??"",names:linkedProjectNames((report.linked_projects??[]).map(project=>({project})))}:null;
 return {box,builtRisky:builtLevel==="risky"&&report.new_audit.level!=="risky",blocked,canConfirm:report.changed&&!blocked&&(!box||allowRisky)};
}

/** Why the update cannot be confirmed, and what to do. */
export function sourceUpdateBlockedText(block:SourceUpdateBlock,locale:string):string{
 const ar=locale==="ar";
 if(!block.names.length)return ar?"بعد التحديث تصير النسخة المبنية مرتفعة المخاطر، ورابط في مجلد مهارات وكيل يوصل لها. ألغِ هذا الرابط، ثم اعرض المعاينة من جديد.":"After the update the built copy is high risk, and a link in an agent's skills folder reaches it. Remove that link, then preview the update again.";
 const list=block.names.join(ar?"، ":", ");
 return ar?`بعد التحديث تصير النسخة المبنية مرتفعة المخاطر، والمهارة مفعّلة بالرابط في: ${list}. حوّلها لنسخ هناك أو ألغِ تفعيلها، ثم اعرض المعاينة من جديد.`:`After the update the built copy is high risk, and the skill is enabled by link in: ${list}. Switch it to a copy there or turn it off, then preview the update again.`;
}
