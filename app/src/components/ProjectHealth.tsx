import { useEffect, useState } from "react";
import { api, asError, type CoreError, type HealthAgent, type HealthLineRemoval, type HealthLinePreview, type HealthLineStatus, type HealthOffPreview } from "../bridge";
import type { Text } from "../i18n";
import { fill, healthText } from "../health-i18n";
import { LOAD_AGENTS, errorAfterProjectChange, levelAction, raiseState } from "../lib/skill-health";
import { agentsMdRefused, codeParts, consentFacts, lineView, offLine, offSteps, type OffLine } from "../lib/health-line";
import { visibleName } from "../lib/paths";
import { reasonText } from "../reasons";
import { Badge } from "./ui/badge";
import { Button } from "./ui/button";
import { Checkbox } from "./ui/checkbox";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogDescription, DialogFooter } from "./ui/dialog";
import { ErrorNotice } from "./common";

/** Text with `code` spans shown as code. */
function Coded({text}:{text:string}){return <>{codeParts(text).map((part,index)=>part.code?<code key={index} dir="ltr">{part.text}</code>:<span key={index}>{part.text}</span>)}</>;}
/** A full path, with hidden characters made visible. */
function FullPath({path,testId}:{path:string;testId?:string}){return <bdi dir="ltr" data-testid={testId} data-full-path={path}>{visibleName(path)}</bdi>;}

/** 0.6 skill health level per agent for one project (SPEC §1.1, §1.6).
 * Raising needs the consent dialog; lowering shows the reports it removes.
 * 0.7: for Claude at level 1, Kinana's line in CLAUDE.local.md, a separate
 * option with its own consent dialog; lowering offers to remove it. */
export function ProjectHealth({project,registered,changes,t}:{project:string;registered:boolean;changes:number;t:Text}){
 const h=healthText(t.locale);
 const [levels,setLevels]=useState<Record<string,number>>({});const [revision,setRevision]=useState(0);
 const [consent,setConsent]=useState<HealthAgent|null>(null);const [off,setOff]=useState<HealthOffPreview|null>(null);
 const [line,setLine]=useState<HealthLineStatus|null>(null);const [linePlan,setLinePlan]=useState<HealthLinePreview|null>(null);const [removal,setRemoval]=useState<HealthLineRemoval|null>(null);
 const [offPlan,setOffPlan]=useState<OffLine>({kind:"none"});const [removeLine,setRemoveLine]=useState(true);
 const [busy,setBusy]=useState(false);const [error,setError]=useState<CoreError|null>(null);
 useEffect(()=>{let active=true;
  void api.healthLevels().then(list=>{if(active)setLevels(Object.fromEntries(list.filter(entry=>entry.project===project).map(entry=>[entry.agent,entry.level])));}).catch(e=>{if(active)setError(asError(e));});
  // The line's status is read on its own, so a damaged record never hides the levels.
  void api.healthLineStatus(project,"claude").then(status=>{if(active)setLine(status);}).catch(e=>{if(active){setLine(null);setError(asError(e));}});
  return()=>{active=false;};},[project,revision]);
 // KIN-26: a successful change in the project (counted by the projects
 // screen) or its registration clears the PROJECT_NOT_REGISTERED notice.
 useEffect(()=>{setError(errorAfterProjectChange);},[changes,registered]);
 const raise=raiseState({registered,busy},t.locale);
 async function run(action:()=>Promise<unknown>){setBusy(true);setError(null);try{await action();}catch(e){const failure=asError(e);setError(failure.code==="PROJECT_NOT_REGISTERED"?{...failure,message:h.notRegistered}:failure);}finally{setBusy(false);setRevision(r=>r+1);}}
 async function preview<T>(load:()=>Promise<T>,show:(value:T)=>void){setBusy(true);setError(null);try{show(await load());}catch(e){setError(asError(e));}finally{setBusy(false);}}
 async function lower(agent:HealthAgent){
  await preview(async()=>{
   const plan=await api.previewHealthOff(project,agent);
   let next:OffLine={kind:"none"};
   if(agent==="claude"&&line?.record){try{next=offLine(true,await api.previewHealthLineRemoval(project,agent),null);}catch(e){next=offLine(true,null,asError(e));}}
   return {plan,next};
  },({plan,next})=>{setOffPlan(next);setRemoveLine(true);setOff(plan);});
 }
 function confirmOff(){
  const plan=off,steps=offSteps(offPlan,removeLine),lineStep=offPlan;setOff(null);if(!plan)return;
  void run(async()=>{for(const step of steps){if(step==="remove_line"&&lineStep.kind==="ready")await api.confirmHealthLineRemoval(plan.project,plan.agent,lineStep.confirmation);else if(step==="health_off")await api.confirmHealthOff(plan.project,plan.agent,plan.confirmation);}});
 }
 const agentName=(agent:string)=>agent==="claude"?t.claude:agent==="cursor"?t.cursor:t.codex;
 const view=lineView(line);const facts=linePlan&&consentFacts(linePlan);
 return <section className="project-health" data-testid="project-health" aria-label={h.level}>
  <div className="project-section-title"><h3>{h.level}</h3></div>
  <p className="project-help">{h.levelHelp}</p>
  {error&&<ErrorNotice error={error} t={t}/>}
  {raise.why&&<p className="project-help" data-testid="health-not-registered">{raise.why}</p>}
  <ul className="health-levels">{LOAD_AGENTS.map(agent=>{const level=levels[agent]??0;const action=levelAction(level);return <li key={agent} data-testid={`health-level-${agent}`} data-level={level}>
   <strong>{agentName(agent)}</strong><Badge variant={level===1?"secondary":"outline"}>{level===1?h.levelOn:h.levelOff}</Badge>
   <Button size="sm" variant="outline" disabled={action==="raise"?raise.disabled:busy} data-testid={`health-${action}-${agent}`} onClick={()=>action==="raise"?setConsent(agent):void lower(agent)}>{action==="raise"?h.raise:h.lower}</Button>
  </li>;})}</ul>
  {view!=="hidden"&&line&&<div className="health-line" data-testid="health-line" data-state={view}>
   <div className="health-line-title"><strong>{t.claude}{" — "}{h.lineTitle}</strong><Badge variant="outline" data-testid="health-line-experimental">{h.lineExperimental}</Badge></div>
   <p className="project-help">{h.lineHelp}</p>
   {agentsMdRefused(error)&&<p className="project-help" data-testid="health-line-agents-md">{h.lineAgentsMd}</p>}
   {view==="offer"?<Button size="sm" variant="outline" disabled={busy} data-testid="health-line-add" onClick={()=>void preview(()=>api.previewHealthLine(project,"claude"),setLinePlan)}>{h.lineAdd}</Button>:<>
    <p className="project-help">{h.lineWritten}{" "}<FullPath path={line.record?.file??line.file} testId="health-line-file"/></p>
    <Button size="sm" variant="outline" disabled={busy} data-testid="health-line-remove" onClick={()=>void preview(()=>api.previewHealthLineRemoval(project,"claude"),setRemoval)}>{line?.record?.already_present?h.lineRemoveRecord:h.lineRemove}</Button>
   </>}
  </div>}
  <Dialog open={!!consent} onOpenChange={open=>{if(!open)setConsent(null);}}><DialogContent closeLabel={t.close} data-testid="health-consent">
   <DialogHeader><DialogTitle>{h.consentTitle}{consent&&<>{" "}<bdi>{agentName(consent)}</bdi></>}</DialogTitle><DialogDescription>{h.consentNote}</DialogDescription></DialogHeader>
   <ul className="consent-list"><li data-testid="consent-read">{h.consentRead}</li><li data-testid="consent-store">{h.consentStore}</li><li data-testid="consent-leave">{h.consentLeave}</li></ul>
   <DialogFooter><Button variant="outline" onClick={()=>setConsent(null)}>{t.cancel}</Button><Button data-testid="health-consent-confirm" disabled={busy} onClick={()=>{const agent=consent;setConsent(null);if(agent)void run(()=>api.raiseHealthLevel(project,agent,true));}}>{h.consentConfirm}</Button></DialogFooter>
  </DialogContent></Dialog>
  <Dialog open={!!off} onOpenChange={open=>{if(!open)setOff(null);}}><DialogContent closeLabel={t.close} data-testid="health-off">
   <DialogHeader><DialogTitle>{h.offTitle}{off&&<>{" "}<bdi>{agentName(off.agent)}</bdi></>}</DialogTitle><DialogDescription data-testid="health-off-count" data-reports={off?.reports}>{off&&fill(h.offBody,{n:off.reports},t.locale)}</DialogDescription></DialogHeader>
   {offPlan.kind==="ready"&&<label className="project-check"><Checkbox data-testid="health-off-line" checked={removeLine} onCheckedChange={value=>setRemoveLine(value===true)}/><span>{offPlan.action==="record_only"?h.lineRecordOnly:h.offLine}</span></label>}
   {offPlan.kind==="blocked"&&<p className="notice" data-testid="health-off-line-blocked" data-code={offPlan.code}>{h.offLineBlocked}{" "}{reasonText(offPlan.code,t.locale)}</p>}
   <DialogFooter><Button variant="outline" onClick={()=>setOff(null)}>{t.cancel}</Button><Button variant="destructive" data-testid="health-off-confirm" disabled={busy} onClick={confirmOff}>{h.offConfirm}</Button></DialogFooter>
  </DialogContent></Dialog>
  <Dialog open={!!linePlan} onOpenChange={open=>{if(!open)setLinePlan(null);}}><DialogContent closeLabel={t.close} data-testid="health-line-consent">
   <DialogHeader><DialogTitle>{h.lineConsentTitle}</DialogTitle><DialogDescription>{h.lineHelp}</DialogDescription></DialogHeader>
   {linePlan&&facts&&<>
    <ul className="consent-list">
     <li>{h.lineFile}{": "}<FullPath path={linePlan.file} testId="line-consent-file"/></li>
     <li data-testid="line-consent-change" data-change={facts.change}>{facts.change==="create"?h.lineCreate:facts.change==="append"?h.lineAppend:h.linePresent}</li>
     <li data-testid="line-consent-bytes" data-bytes={facts.bytes}>{fill(h.lineBlock,{n:facts.bytes},t.locale)}</li>
    </ul>
    <pre className="health-line-block" dir="ltr" data-testid="line-consent-block">{facts.lines.join("\n")}</pre>
    <ul className="consent-list">
     {facts.git&&<li data-testid="line-consent-git"><Coded text={h.lineGit}/></li>}
     <li data-testid="line-consent-gitignore"><Coded text={h.lineGitignore}/></li>
     <li data-testid="line-consent-session">{h.lineEverySession}</li>
    </ul>
   </>}
   <DialogFooter><Button variant="outline" onClick={()=>setLinePlan(null)}>{t.cancel}</Button><Button data-testid="health-line-confirm" disabled={busy} onClick={()=>{const plan=linePlan;setLinePlan(null);if(plan)void run(()=>api.confirmHealthLine(plan.project,plan.agent,plan.confirmation));}}>{h.lineConfirm}</Button></DialogFooter>
  </DialogContent></Dialog>
  <Dialog open={!!removal} onOpenChange={open=>{if(!open)setRemoval(null);}}><DialogContent closeLabel={t.close} data-testid="health-line-removal">
   <DialogHeader><DialogTitle>{removal?.action==="record_only"?h.lineRemoveRecord:h.lineRemoveTitle}</DialogTitle><DialogDescription data-testid="line-removal-action" data-action={removal?.action}>{removal&&(removal.action==="delete_file"?h.lineDeleteFile:removal.action==="record_only"?h.lineRecordOnly:fill(h.lineRemoveBlock,{n:removal.removed_bytes},t.locale))}</DialogDescription></DialogHeader>
   {removal&&<p className="project-help">{h.lineFile}{": "}<FullPath path={removal.file}/></p>}
   <DialogFooter><Button variant="outline" onClick={()=>setRemoval(null)}>{t.cancel}</Button><Button variant="destructive" data-testid="health-line-removal-confirm" disabled={busy} onClick={()=>{const plan=removal;setRemoval(null);if(plan)void run(()=>api.confirmHealthLineRemoval(plan.project,plan.agent,plan.confirmation));}}>{removal?.action==="record_only"?h.lineRemoveRecord:h.lineRemoveConfirm}</Button></DialogFooter>
  </DialogContent></Dialog>
 </section>;
}
