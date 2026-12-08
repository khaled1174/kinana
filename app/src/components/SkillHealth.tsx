import { useEffect, useState } from "react";
import { api, asError, type CoreError, type HealthItem, type SkillHealth as Health } from "../bridge";
import type { Text } from "../i18n";
import { fill, healthText, ruleText } from "../health-i18n";
import { anyEnabled, evalGuideLine, evalsLines, loadRows, reportField, type Finding } from "../lib/skill-health";
import { visibleName } from "../lib/paths";
import { reasonText } from "../reasons";
import { Badge } from "./ui/badge";
import { ErrorNotice } from "./common";
import { PathView } from "./PathView";
import { UiMark } from "./UiMark";
import { ImprovementPart } from "./Improvement";

/** 0.6 «صحة المهارة» (SPEC §1.6): under the audit, above the tabs, always shown. */
export function SkillHealth({id,revision,t,onVaultChange}:{id:string;revision:string;t:Text;onVaultChange?:()=>void}){
 const h=healthText(t.locale);
 const [health,setHealth]=useState<Health>();const [error,setError]=useState<CoreError>();
 // 0.9: «اقترح تحسينًا» reads health again after its own actions (the
 // waiting proposal is local state, outside the revision).
 const [reload,setReload]=useState(0);
 useEffect(()=>{setHealth(undefined);},[id,revision]);
 useEffect(()=>{let active=true;setError(undefined);void api.skillHealth(id).then(data=>{if(active)setHealth(data);}).catch(e=>{if(active)setError(asError(e));});return()=>{active=false;};},[id,revision,reload]);
 const number=(n:number)=>new Intl.NumberFormat(t.locale).format(n);
 const agentName=(agent:string)=>agent==="claude"?t.claude:agent==="cursor"?t.cursor:agent==="codex"?t.codex:agent;
 const finding=(f:Finding)=><li key={f.rule} data-testid="load-finding" data-rule={f.rule} data-effect={f.effect}><bdi className="rule-id">{f.rule}</bdi>{" "}<span>{ruleText(f.rule,t.locale)}</span>{f.source&&<span className="finding-source">{" "}<UiMark/>{" "}{h.source}: <bdi dir="ltr">{f.source}</bdi>{f.read_on&&<>{" "}<UiMark/>{" "}{h.readOn} <bdi>{f.read_on}</bdi></>}</span>}</li>;
 if(error)return <section className="skill-health" data-testid="skill-health" aria-label={h.title}><h3>{h.title}</h3><ErrorNotice error={error} t={t}/></section>;
 if(!health)return <section className="skill-health" data-testid="skill-health" aria-busy="true" aria-label={h.title}><h3>{h.title}</h3><p className="notice" role="status">{t.loading}</p></section>;
 const rows=loadRows(health.agent_load);const reports=health.reports;const evals=evalsLines(health.evals,t.locale);
 return <section className="skill-health" data-testid="skill-health" aria-label={h.title}>
  <h3>{h.title}</h3>
  <section className="health-part" data-testid="health-reports" data-total={reports.total}>
   <h4>{h.reports}</h4>
   {!anyEnabled(health.levels)&&reports.total===0?<div className="health-empty" data-testid="health-reports-off"><p>{h.noLevel}</p><p className="notice">{h.noLevelBody}</p><p className="notice" data-testid="health-experimental">{h.experimental}</p></div>:<>
    <p data-testid="health-report-counts">{fill(h.reportsCount,{days:reports.retention_days,n:reports.total},t.locale)}{" "}<UiMark/>{" "}{h.failed} <bdi>{number(reports.by_outcome.failed)}</bdi>{" "}<UiMark/>{" "}{h.partial} <bdi>{number(reports.by_outcome.partial)}</bdi>{" "}<UiMark/>{" "}{h.worked} <bdi>{number(reports.by_outcome.worked)}</bdi></p>
    {reports.items.length===0?<><p className="notice">{h.noReports}</p><p className="notice" data-testid="health-experimental">{h.experimental}</p></>:<>
     <p className="agent-text-note" data-testid="agent-text-note">{h.agentText}</p>
     <ol className="health-report-list">{reports.items.map(item=><Report key={item.id} item={item} t={t} agentName={agentName}/>)}</ol>
    </>}
   </>}
  </section>
  <ImprovementPart id={id} health={health} t={t} onReload={()=>setReload(n=>n+1)} onVaultChange={()=>onVaultChange?.()}/>
  <section className="health-part" data-testid="health-compatibility">
   <h4>{h.compatibility}</h4>
   <p className="notice">{h.hintNote}</p>
   <ul className="load-rows">{rows.agents.map(row=><li key={row.agent} data-testid={`load-row-${row.agent}`} data-status={row.status}><div className="load-row-head"><strong>{agentName(row.agent)}</strong><Badge variant={row.status==="loads"?"outline":"secondary"}>{h[row.status]}</Badge></div>{row.findings.length>0&&<ul className="load-findings">{row.findings.map(finding)}</ul>}</li>)}
    {rows.spec.length>0&&<li data-testid="load-row-spec"><details><summary>{h.specHints} (<bdi>{number(rows.spec.length)}</bdi>)</summary><ul className="load-findings">{rows.spec.map(finding)}</ul></details></li>}
   </ul>
  </section>
  <section className="health-part" data-testid="health-style">
   <h4>{h.style}</h4>
   {rows.style.length?<ul className="load-findings">{rows.style.map(finding)}</ul>:<p className="notice">{h.noStyle}</p>}
  </section>
  <section className="health-part" data-testid="health-evals" data-status={health.evals.status}>
   <h4>{h.tests}</h4>
   {evals.status==="absent"?<p className="notice">{evals.text}</p>:evals.status==="invalid"?<p role="status" data-testid="evals-invalid" data-reason={evals.code}>{evals.text}{" "}<UiMark/>{" "}{evals.reason}</p>:<>
    <p>{evals.text}</p>
    <table className="evals-table"><thead><tr><th>ID</th><th>{h.promptChars}</th><th>{h.expectedOutput}</th><th>{h.files}</th><th>{h.expectations}</th></tr></thead><tbody>{(health.evals.status==="valid"?health.evals.items:[]).map(item=><tr key={item.id} data-testid="eval-item"><td><bdi>{visibleName(item.id)}</bdi></td><td>{number(item.prompt_chars)}</td><td>{item.has_expected_output?h.yes:h.no}</td><td>{number(item.files)}</td><td>{number(item.expectations)}</td></tr>)}</tbody></table>
   </>}
   {evals.warnings.map(warning=><p key={warning.code} className="notice" data-testid="evals-warning" data-code={warning.code}>{warning.text}</p>)}
   <EvalGuideView health={health} t={t}/>
  </section>
 </section>;
}

/** 0.8: evals/EVAL.md under the evals.json status, plain text, counts only. */
function EvalGuideView({health,t}:{health:Health;t:Text}){
 const line=evalGuideLine(health.eval_guide,t.locale);
 if(line.kind==="none")return null;
 if(line.kind==="invalid")return <p role="status" data-testid="eval-guide" data-status="invalid" data-reason={line.code}>{line.text}{" "}<UiMark/>{" "}{line.reason}</p>;
 return <p data-testid="eval-guide" data-status="present" data-headings-only={line.headingsOnly}>{line.text}{line.headingsOnly&&<>{" "}<UiMark/>{" "}{healthText(t.locale).evalGuideHeadingsOnly}</>}</p>;
}

/** One report: who, where, when, and the fields as raw text only. */
function Report({item,t,agentName}:{item:HealthItem;t:Text;agentName:(agent:string)=>string}){
 const h=healthText(t.locale);
 const fields=([["tried",item.tried],["expected",item.expected],["happened",item.happened],["fix",item.fix]] as const);
 return <li className="health-report" data-testid="health-report" data-outcome={item.outcome} data-report={item.id}>
  <div className="health-report-head"><Badge variant="outline">{agentName(item.agent)}</Badge><Badge variant="secondary">{h[item.outcome]}</Badge><time dateTime={item.received_at}>{new Date(item.received_at).toLocaleString(t.locale)}</time>{!item.same_skill_version&&<span className="notice">{h.olderVersion}</span>}</div>
  <p className="project-path"><PathView path={item.project}/></p>
  <dl className="report-fields">{fields.map(([name,value])=>{const field=reportField(value);if(field.kind==="absent")return null;return <div key={name} data-testid={`report-${name}`}><dt>{h[name]}</dt>{field.kind==="withheld"?<dd className="withheld" data-withheld="true">{h.withheld}</dd>:<dd className="raw-agent-text" dir="auto">{field.lines.map((line,i)=><span key={i} className="raw-line">{line}</span>)}</dd>}</div>;})}</dl>
 </li>;
}
