// 0.6 skill health (SPEC §1.6 and §3): pure helpers for the window.
// Report text was written by an agent: it is shown raw, never as Markdown,
// links or controls, with hidden characters in the shared escaped form.
import {visibleName} from "./paths.ts";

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

/** The level switch: what a click on a project and agent asks for. */
export function levelAction(level:number):"raise"|"lower"{return level===1?"lower":"raise";}
