import { useEffect, useState } from "react";
import { api, asError, type CoreError, type HealthAgent, type HealthOffPreview } from "../bridge";
import type { Text } from "../i18n";
import { fill, healthText } from "../health-i18n";
import { LOAD_AGENTS, levelAction } from "../lib/skill-health";
import { Badge } from "./ui/badge";
import { Button } from "./ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogDescription, DialogFooter } from "./ui/dialog";
import { ErrorNotice } from "./common";

/** 0.6 skill health level per agent for one project (SPEC §1.1, §1.6).
 * Raising needs the consent dialog; lowering shows the reports it removes. */
export function ProjectHealth({project,t}:{project:string;t:Text}){
 const h=healthText(t.locale);
 const [levels,setLevels]=useState<Record<string,number>>({});const [revision,setRevision]=useState(0);
 const [consent,setConsent]=useState<HealthAgent|null>(null);const [off,setOff]=useState<HealthOffPreview|null>(null);
 const [busy,setBusy]=useState(false);const [error,setError]=useState<CoreError|null>(null);
 useEffect(()=>{let active=true;void api.healthLevels().then(list=>{if(active)setLevels(Object.fromEntries(list.filter(entry=>entry.project===project).map(entry=>[entry.agent,entry.level])));}).catch(e=>{if(active)setError(asError(e));});return()=>{active=false;};},[project,revision]);
 async function run(action:()=>Promise<unknown>){setBusy(true);setError(null);try{await action();setRevision(r=>r+1);}catch(e){const failure=asError(e);setError(failure.code==="PROJECT_NOT_REGISTERED"?{...failure,message:h.notRegistered}:failure);}finally{setBusy(false);}}
 async function lower(agent:HealthAgent){setBusy(true);setError(null);try{setOff(await api.previewHealthOff(project,agent));}catch(e){setError(asError(e));}finally{setBusy(false);}}
 const agentName=(agent:string)=>agent==="claude"?t.claude:agent==="cursor"?t.cursor:t.codex;
 return <section className="project-health" data-testid="project-health" aria-label={h.level}>
  <div className="project-section-title"><h3>{h.level}</h3></div>
  <p className="project-help">{h.levelHelp}</p>
  {error&&<ErrorNotice error={error} t={t}/>}
  <ul className="health-levels">{LOAD_AGENTS.map(agent=>{const level=levels[agent]??0;const action=levelAction(level);return <li key={agent} data-testid={`health-level-${agent}`} data-level={level}>
   <strong>{agentName(agent)}</strong><Badge variant={level===1?"secondary":"outline"}>{level===1?h.levelOn:h.levelOff}</Badge>
   <Button size="sm" variant="outline" disabled={busy} data-testid={`health-${action}-${agent}`} onClick={()=>action==="raise"?setConsent(agent):void lower(agent)}>{action==="raise"?h.raise:h.lower}</Button>
  </li>;})}</ul>
  <Dialog open={!!consent} onOpenChange={open=>{if(!open)setConsent(null);}}><DialogContent closeLabel={t.close} data-testid="health-consent">
   <DialogHeader><DialogTitle>{h.consentTitle}{consent&&<>{" "}<bdi>{agentName(consent)}</bdi></>}</DialogTitle><DialogDescription>{h.consentNote}</DialogDescription></DialogHeader>
   <ul className="consent-list"><li data-testid="consent-read">{h.consentRead}</li><li data-testid="consent-store">{h.consentStore}</li><li data-testid="consent-leave">{h.consentLeave}</li></ul>
   <DialogFooter><Button variant="outline" onClick={()=>setConsent(null)}>{t.cancel}</Button><Button data-testid="health-consent-confirm" disabled={busy} onClick={()=>{const agent=consent;setConsent(null);if(agent)void run(()=>api.raiseHealthLevel(project,agent,true));}}>{h.consentConfirm}</Button></DialogFooter>
  </DialogContent></Dialog>
  <Dialog open={!!off} onOpenChange={open=>{if(!open)setOff(null);}}><DialogContent closeLabel={t.close} data-testid="health-off">
   <DialogHeader><DialogTitle>{h.offTitle}{off&&<>{" "}<bdi>{agentName(off.agent)}</bdi></>}</DialogTitle><DialogDescription data-testid="health-off-count" data-reports={off?.reports}>{off&&fill(h.offBody,{n:off.reports},t.locale)}</DialogDescription></DialogHeader>
   <DialogFooter><Button variant="outline" onClick={()=>setOff(null)}>{t.cancel}</Button><Button variant="destructive" data-testid="health-off-confirm" disabled={busy} onClick={()=>{const plan=off;setOff(null);if(plan)void run(()=>api.confirmHealthOff(plan.project,plan.agent,plan.confirmation));}}>{h.offConfirm}</Button></DialogFooter>
  </DialogContent></Dialog>
 </section>;
}
