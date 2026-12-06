// 0.6 skill health (SPEC §1.6 and §3): pure helpers for the window.
// Report text was written by an agent: it is shown raw, never as Markdown,
// links or controls, with hidden characters in the shared escaped form.
import {visibleName} from "./paths.ts";
import {fill, healthText} from "../health-i18n.ts";
import {reasonText} from "../reasons.ts";
import type {EvalGuideState, EvalsState} from "../bridge.ts";

export type EvalsLines={status:"absent";text:string;warnings:[]}|{status:"valid";text:string;warnings:{code:string;text:string}[]}|{status:"invalid";text:string;reason:string;code:string;warnings:{code:string;text:string}[]};

/** 0.8 item 45: the evals status names the file that was read
 * (evals/evals.json first, else evals.json at the root), and each warning is
 * a line of its own. */
export function evalsLines(evals:EvalsState,locale:string):EvalsLines{
 const h=healthText(locale);
 if(evals.status==="absent")return {status:"absent",text:h.evalsAbsent,warnings:[]};
 const warnings=evals.warnings.map(code=>({code,text:reasonText(code,locale)}));
 if(evals.status==="invalid")return {status:"invalid",text:h.evalsInvalid.replace("{file}",evals.file),reason:reasonText(evals.reason_code,locale),code:evals.reason_code,warnings};
 return {status:"valid",text:fill(h.evalsValid,{n:evals.count},locale).replace("{file}",evals.file),warnings};
}

export type Effect="loads"|"loads_with_caveat"|"contradicts_docs"|"does_not_load"|"hint";
export type Finding={rule:string;category:"docs"|"spec"|"style";effect:Effect;source?:string;read_on?:string};
export type LoadRow={agent:string;status:Effect;findings:Finding[]};
export const LOAD_AGENTS=["claude","codex","cursor"] as const;

/** The three agent rows, each `loads` when it has no finding, then the
 * specification hints (collapsed in the window) and the style suggestions. */
export function loadRows(rows:readonly LoadRow[]):{agents:{agent:typeof LOAD_AGENTS[number];status:Effect;findings:Finding[]}[];spec:Finding[];style:Finding[]}{
 const byAgent=new Map(rows.map(row=>[row.agent,row]));
 const any=byAgent.get("any")?.findings??[];
 return {
  agents:LOAD_AGENTS.map(agent=>{const row=byAgent.get(agent);return {agent,status:row?.status??"loads",findings:row?.findings??[]};}),
  spec:any.filter(finding=>finding.category==="spec"),
  style:any.filter(finding=>finding.category==="style"),
 };
}

/** The activation preview's line: only when the status for that agent is not `loads`. */
export function previewWarning(rows:readonly LoadRow[],agent:string):{status:Effect;rules:string[]}|null{
 const row=rows.find(item=>item.agent===agent);
 if(!row||row.status==="loads"||row.status==="hint")return null;
 return {status:row.status,rules:row.findings.filter(finding=>finding.effect===row.status).map(finding=>finding.rule)};
}

/** Whether any registered project and agent is at level 1. */
export function anyEnabled(levels:readonly {level:number}[]):boolean{return levels.some(level=>level.level===1);}

/** A report field for display: `null` means withheld; anything else is the
 * saved text with hidden characters made visible, line breaks kept. */
export function reportField(value:string|null|undefined):{kind:"absent"}|{kind:"withheld"}|{kind:"text";lines:string[]}{
 if(value===undefined)return {kind:"absent"};
 if(value===null)return {kind:"withheld"};
 return {kind:"text",lines:value.split("\n").map(visibleName)};
}

/** KIN-26 (owner, RC2 notes, 0.8): «تفعيل» waits until the project is
 * registered (its first activation from Kinana registers it), and a line
 * says why instead of a PROJECT_NOT_REGISTERED notice after the click. */
export function raiseState(state:{registered:boolean;busy:boolean},locale:string):{disabled:boolean;why:string|null}{
 if(!state.registered)return {disabled:true,why:healthText(locale).notRegisteredLine};
 return {disabled:state.busy,why:null};
}

/** KIN-26: the PROJECT_NOT_REGISTERED notice goes after any successful
 * change in the project; any other notice stays. */
export function errorAfterProjectChange<E extends {code:string}>(error:E|null):E|null{
 return error?.code==="PROJECT_NOT_REGISTERED"?null:error;
}

/** The level switch: what a click on a project and agent asks for. */
export function levelAction(level:number):"raise"|"lower"{return level===1?"lower":"raise";}

export type EvalGuideLine={kind:"none"}|{kind:"present";text:string;headingsOnly:boolean}|{kind:"invalid";code:string;text:string;reason:string};

/** 0.8: the line under the evals.json status for evals/EVAL.md. Nothing when
 * it is absent; counts only when present, plain text, never the file's text. */
export function evalGuideLine(guide:EvalGuideState|undefined,locale:string):EvalGuideLine{
 const h=healthText(locale);
 if(!guide||guide.status==="absent")return {kind:"none"};
 if(guide.status==="invalid")return {kind:"invalid",code:guide.reason_code,text:h.evalGuideInvalid,reason:reasonText(guide.reason_code,locale)};
 const {questions:q,behaviors:b,negatives:n}=guide.sections;
 return {kind:"present",text:fill(h.evalGuide,{q,b,n},locale),headingsOnly:!guide.substantive};
}
