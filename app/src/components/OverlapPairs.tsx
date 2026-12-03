import { Fragment, useMemo, useState } from "react";
import type { Groups, Skill } from "../bridge";
import type { Text } from "../i18n";
import { visibleName } from "../lib/paths";
import { candidatePairs, pairSummary, reasonPart, splitSkipped, type OverlapPair } from "../lib/overlap-pairs";
import { Badge } from "./ui/badge";
import { Button } from "./ui/button";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogDescription, DialogFooter } from "./ui/dialog";
import { EmptyNotice, categoryLabel } from "./common";
import { SkillPairNames } from "./UiMark";

type Props={t:Text;groups:Groups|undefined;skills:Skill[];skipped:{skill_ids:string[]}[];busy:boolean;onAlternatives:(pair:OverlapPair)=>void;onSkip:(pair:OverlapPair)=>void;onRestore:(pair:OverlapPair)=>void};

/** Fill `{name}` placeholders with isolated text, so IDs never reorder the sentence. */
function filled(template:string,values:Record<string,string>){
 return template.split(/(\{\w+\})/).map((part,i)=>{const key=/^\{(\w+)\}$/.exec(part)?.[1];return key&&key in values?<bdi key={i}>{values[key]}</bdi>:<Fragment key={i}>{part}</Fragment>;});
}

function Reason({t,reason,name}:{t:Text;reason:string;name:(id:string)=>string}){
 const part=reasonPart(reason);
 if(part.code==="agent_overlap")return <>{filled(part.legacy?t.reasonAgentOverlapLegacy:t.reasonAgentOverlap,{from:name(part.from),to:name(part.to)})}</>;
 if(part.code==="role_similarity"){const n=(v:number)=>new Intl.NumberFormat(t.locale).format(v);return <>{filled(t.reasonRoleSimilarity,{shared:n(part.shared),union:n(part.union)})}</>;}
 return <bdi>{part.raw}</bdi>;
}

export function OverlapPairs({t,groups,skills,skipped,busy,onAlternatives,onSkip,onRestore}:Props){
 const [reviewing,setReviewing]=useState<OverlapPair|null>(null);
 const byId=useMemo(()=>new Map(skills.map(skill=>[skill.id,skill])),[skills]);
 const name=(id:string)=>{const skill=byId.get(id);return skill?visibleName(skill.name):id;};
 const {shown,skipped:hidden}=useMemo(()=>splitSkipped(candidatePairs(groups?.candidates??[]),skipped),[groups,skipped]);
 const card=(pair:OverlapPair,skippedCard:boolean)=><article key={pair.key} className="bundle-card pair-card" data-testid={skippedCard?"skipped-pair":"pair-card"} data-pair={pair.key}>
  <div className="pair-skills">{pair.ids.map(id=>{const summary=pairSummary(byId.get(id));return <section key={id} className="pair-skill" data-testid="pair-skill" data-skill={id}><h2 dir="auto" title={id}>{name(id)}</h2><p data-testid="pair-skill-summary" data-kind={summary.kind}>{summary.kind==="none"?t.pairNoSummary:<><span className="pair-label">{summary.kind==="role"?t.role:t.description}:</span>{" "}<span dir="auto">{summary.text}</span></>}</p></section>;})}</div>
  <Badge variant="outline">{pair.category?categoryLabel(t,pair.category):t.none}</Badge>
  <div className="pair-reasons" data-testid="pair-reasons"><h3>{t.pairReasons}</h3><ul>{pair.reasons.map(reason=><li key={reason} dir="auto" data-testid="pair-reason" data-code={reasonPart(reason).code??"raw"}><Reason t={t} reason={reason} name={name}/></li>)}</ul></div>
  {skippedCard?<Button variant="outline" size="sm" data-testid="pair-restore" disabled={busy} onClick={()=>onRestore(pair)}>{t.restorePair}</Button>:<Button variant="outline" size="sm" data-testid="pair-review" disabled={busy} onClick={()=>setReviewing(pair)}>{t.reviewPair}</Button>}
 </article>;
 return <>
  {shown.length?<div className="bundle-list" data-testid="pair-list">{shown.map(pair=>card(pair,false))}</div>:<EmptyNotice title={t.noGroups}/>}
  {hidden.length>0&&<details className="skipped-pairs" data-testid="skipped-pairs" data-count={hidden.length}><summary>{t.skippedPairs} ({new Intl.NumberFormat(t.locale).format(hidden.length)})</summary><div className="bundle-list">{hidden.map(pair=>card(pair,true))}</div></details>}
  <Dialog open={!!reviewing} onOpenChange={open=>{if(!open)setReviewing(null);}}><DialogContent closeLabel={t.close} data-testid="pair-review-dialog">
   <DialogHeader><DialogTitle>{t.reviewPairTitle}</DialogTitle><DialogDescription>{t.reviewPairBody}</DialogDescription></DialogHeader>
   {reviewing&&<p className="notice" data-testid="pair-review-names"><bdi><SkillPairNames names={reviewing.ids.map(name)}/></bdi></p>}
   <div className="pair-choices">
    <div><Button data-testid="pair-alternatives" disabled={busy} onClick={()=>{const pair=reviewing;setReviewing(null);if(pair)onAlternatives(pair);}}>{t.pairAlternatives}</Button><p className="notice">{t.pairAlternativesNote}</p></div>
    <div><Button variant="outline" data-testid="pair-skip" disabled={busy} onClick={()=>{const pair=reviewing;setReviewing(null);if(pair)onSkip(pair);}}>{t.pairDifferent}</Button><p className="notice">{t.pairDifferentNote}</p></div>
   </div>
   <DialogFooter><Button variant="ghost" data-testid="pair-review-cancel" onClick={()=>setReviewing(null)}>{t.cancel}</Button></DialogFooter>
  </DialogContent></Dialog>
 </>;
}
