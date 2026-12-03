// 0.7 level 1, option B: pure helpers for Kinana's block in the project's
// CLAUDE.local.md (owner decisions 2026-11-30). The block is fixed text from
// core; the window only shows it, and asks before every write or removal.

/** What the project details show for the line: nothing, the offer (Claude at
 * level 1, off until the user asks), or the recorded line with its removal.
 * A recorded line stays removable after the level is lowered. */
export type LineView="hidden"|"offer"|"written";
export function lineView(status:{offered:boolean;record:unknown}|null|undefined):LineView{
 if(!status)return "hidden";
 if(status.record)return "written";
 return status.offered?"offer":"hidden";
}

/** The consent dialog's facts, from the write preview. */
export function consentFacts(preview:{action:string;block:string;block_bytes:number;git_repository:boolean}):{change:"create"|"append"|"already_present";lines:string[];bytes:number;git:boolean}{
 const change=preview.action==="create"||preview.action==="already_present"?preview.action:"append";
 return {change,lines:blockLines(preview.block),bytes:preview.block_bytes,git:preview.git_repository};
}

/** The block's lines as shown, without their line endings. */
export function blockLines(block:string):string[]{
 const lines=block.split(/\r?\n/);
 if(lines.at(-1)==="")lines.pop();
 return lines;
}

/** Text with `code` spans, as the dialog shows it: the backticks mark code
 * and are not shown. */
export function codeParts(text:string):{text:string;code:boolean}[]{
 return text.split("`").map((part,index)=>({text:part,code:index%2===1})).filter(part=>part.text!=="");
}

/** The line part of the lowering-to-0 dialog. With a recorded line, its
 * removal is offered and checked by default; a removal that cannot be
 * previewed (an edited block) is shown with its reason and not done. */
export type OffLine={kind:"none"}|{kind:"ready";confirmation:string;action:string;removed_bytes:number}|{kind:"blocked";code:string};
export function offLine(recorded:boolean,removal:{confirmation:string;action:string;removed_bytes:number}|null,error:{code:string;reason_code?:string}|null):OffLine{
 if(!recorded)return {kind:"none"};
 if(error)return {kind:"blocked",code:error.reason_code||error.code};
 if(!removal)return {kind:"none"};
 return {kind:"ready",confirmation:removal.confirmation,action:removal.action,removed_bytes:removal.removed_bytes};
}

/** The confirmed lowering, in order: the line first (so a refusal stops
 * before anything else changes), then the level and its reports. */
export function offSteps(line:OffLine,removeLine:boolean):("remove_line"|"health_off")[]{
 return line.kind==="ready"&&removeLine?["remove_line","health_off"]:["health_off"];
}

/** The write was refused because the project relies on AGENTS.md alone
 * (owner decision 2026-11-30, option A): the window adds that level 1 still
 * works there, only without the automatic report. */
export function agentsMdRefused(error:{code:string}|null|undefined):boolean{
 return error?.code==="SKILL_HEALTH_LINE_AGENTS_MD";
}
