import { UiMark } from "./UiMark";
import {AuditDetails} from "./AuditDetails";
import {visibleName} from "../lib/paths";
import {afterClassification} from "../lib/classification";
import {PathView} from "./PathView";
import {CodeNotices} from "./CodeNotices";
import {reasonText} from "../reasons";
import { useCallback, useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { FolderPlus, FolderKanban, RefreshCw, Plus, Package, Link2, Copy, Unlink, ArrowRightLeft, Search, ListOrdered } from "lucide-react";
import { api, projectApi, asError, emptyFilter, type Catalog, type Bundle, type CoreError, type Project, type ProjectPreview, type ProjectRequest, type Skill, type Spread } from "../bridge";
import type { Text } from "../i18n";
import { projectMessages } from "../project-i18n";
import { Button } from "./ui/button";
import { Input } from "./ui/input";
import { Badge } from "./ui/badge";
import { Checkbox } from "./ui/checkbox";
import { Progress } from "./ui/progress";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogDescription, DialogFooter } from "./ui/dialog";
import { Choice, EmptyNotice, ErrorNotice } from "./common";
import { ClassifyDialog } from "./ClassifyDialog";
import { ScanDialog } from "./ScanDialog";
import { SkillSpread } from "./SkillSpread";
import { ProjectHealth } from "./ProjectHealth";
import { healthText, ruleText } from "../health-i18n";
import { previewWarning, type LoadRow } from "../lib/skill-health";
import { activationMode, followProjectJob, linkWarning, needsConsent, projectCloseAction, type NetworkProject, type ProjectPhase } from "../lib/network-project";

type Operation = {action:"use"|"unuse"|"adopt";bundle?:boolean;id?:string;ids?:string[];agent?:string};
function within(path:string, parent:string) {
 const parts=(value:string)=>value.normalize("NFC").toLowerCase().split("/").filter(part=>part&&part!==".");
 const components=parts(path);
 return parts(parent).every((part,index)=>part===components[index]);
}

export function ProjectsScreen({t,home,onImported}:{t:Text;home:string;onImported:(committed:boolean)=>void}) {
 const p=projectMessages[t.locale as "ar"|"en"];
 const [paths,setPaths]=useState<string[]>([]),[selected,setSelected]=useState<string|null>(null),[projects,setProjects]=useState<Project[]>([]);
 const [query,setQuery]=useState(""),[loading,setLoading]=useState(false),[error,setError]=useState<CoreError|null>(null),[operation,setOperation]=useState<Operation|null>(null),[notice,setNotice]=useState(false);
 const [catalog,setCatalog]=useState<Catalog|null>(null);
 const [skipped,setSkipped]=useState<string[]>([]);
 // KIN-26: successful changes in a project, for skill health's notice.
 const [changes,setChanges]=useState(0);
 const [scan,setScan]=useState<string[]|null>(null);
 // V3: the spread view inspects the same projects; it loads only while open.
 const [view,setView]=useState<"projects"|"spread">("projects"),[spread,setSpread]=useState<Spread|null>(null),[spreadRevision,setSpreadRevision]=useState(0);
 // 0.8 phase 1: the network panel reloads after a refresh or a closed dialog.
 const [networkRevision,setNetworkRevision]=useState(0);
 const refreshSequence=useRef(0);
 const refresh=useCallback(async()=>{
  const sequence=++refreshSequence.current;
  setSpreadRevision(r=>r+1);
  setLoading(true);
  setError(null);
  try {
   const [report,vault]=await Promise.all([projectApi.list(paths),api.catalog(emptyFilter)]);
   if(sequence===refreshSequence.current){setProjects(report);setCatalog(vault);}
  } catch(e) {
   if(sequence===refreshSequence.current){setCatalog(null);setError(asError(e));}
  } finally {
   if(sequence===refreshSequence.current)setLoading(false);
  }
 },[paths]);
 useEffect(()=>{void refresh();},[refresh]);
 useEffect(()=>{if(view!=="spread")return;let active=true;setSpread(null);void projectApi.spread(paths).then(report=>{if(active)setSpread(report);}).catch(e=>{if(active)setError(asError(e));});return()=>{active=false;};// refresh() bumps spreadRevision, also when the chosen paths change.
 // eslint-disable-next-line react-hooks/exhaustive-deps
 },[view,spreadRevision]);
 const project=projects.find(item=>item.path===selected);
 const skillHashes=new Map(catalog?.items.map(({skill})=>[skill.id,skill.content_hash]));
 const local=project?.local??[];
 const matching=local.filter(({entry})=>entry.status==="duplicate"&&entry.skill_id&&
  entry.content_hash&&skillHashes.get(entry.skill_id)===entry.content_hash);
 const unmanaged=local.filter(item=>!matching.includes(item));
 const importRoots=[...new Set(local.filter(({entry})=>entry.status!=="broken").map(({entry})=>entry.path))];
 const importAvailable=project&&catalog&&home&&
  !within(project.path,catalog.vault)&&!within(catalog.vault,project.path)&&
  !within(home,project.path)&&!within(project.path,home+"/.kinana");
 const count=importRoots.length.toLocaleString(t.locale);
 const [recentImport,setRecentImport]=useState<{project:string;ids:string[]}>();
 const [classifyImported,setClassifyImported]=useState<string[]>();
 const canOfferImport=importAvailable&&importRoots.length>0&&!skipped.includes(project.path);
 function skipImport(path:string){setSkipped(old=>old.includes(path)?old:[...old,path]);}
 function localSkill({agent,entry}:Project["local"][number],skillId?:string|null){
  return <article key={`${agent}-${entry.path}`} className="local-row"
    data-testid={skillId?"project-linked-skill":undefined} data-skill-id={skillId??undefined}>
   <div>
    <strong dir="auto">{visibleName(entry.name||entry.path.split("/").at(-1)||"")}</strong>
    <Badge variant="outline">{agent==="claude"?t.claude:agent==="cursor"?t.cursor:t.codex}</Badge>
    {skillId?<Badge variant="secondary"><bdi>{visibleName(skillId)}</bdi></Badge>:
     <Badge variant="secondary">{entry.status in t?t[entry.status as keyof Text]:entry.status}</Badge>}
   </div>
   <p className="project-path"><PathView path={entry.path} project={project?.path}/></p>
   {entry.error&&<p dir="auto" className="notice">{reasonText("IMPORT_ITEM_INVALID",t.locale)}</p>}
  </article>;
 }
 async function choose(){try {const path=await open({directory:true,multiple:false,title:p.choose});if(typeof path==="string"){setPaths(old=>Array.from(new Set([...old,path])));setSelected(path);setNotice(false);}}catch(e){setError(asError(e));}}
 return <div className="projects-screen">
  <div className="projects-toolbar"><label className="project-search"><Search/><Input aria-label={p.search} placeholder={p.search} value={query} onChange={e=>setQuery(e.target.value)}/></label><Button variant="outline" data-testid="refresh-projects" disabled={loading} onClick={()=>void refresh()} aria-label={p.refresh} title={p.refresh}><RefreshCw/></Button><Button variant={view==="spread"?"secondary":"outline"} data-testid="open-skill-spread" aria-pressed={view==="spread"} onClick={()=>setView(v=>v==="spread"?"projects":"spread")}><ListOrdered/>{p.spread}</Button><Button variant="outline" data-testid="choose-project" onClick={()=>void choose()}><FolderPlus/>{p.choose}</Button></div>
  {error&&<ErrorNotice error={error} t={t}/>}
  {notice&&<div className="project-success" role="status" data-testid="project-success"><strong>{p.done}</strong><p>{p.reload}</p></div>}
  {view==="spread"?(spread?<SkillSpread t={t} spread={spread} onOpenProject={path=>{setSelected(path);setNotice(false);setView("projects");}}/>:!error&&<p className="notice" role="status" data-testid="skill-spread-loading">{t.loading}</p>):<>
  <div className="projects-layout" aria-busy={loading}>
   <section className="project-list" aria-label={t.projects}>{loading&&!projects.length?<p className="notice">{t.loading}</p>:projects.length?projects.filter(item=>item.path.toLocaleLowerCase().includes(query.toLocaleLowerCase())).map(item=><button type="button" className="project-row" key={item.path} data-testid="project-row" data-path={item.path} data-selected={item.path===selected} onClick={()=>{setSelected(item.path);setNotice(false);}}><FolderKanban/><div><strong dir="auto">{visibleName((item.name)??"")}</strong><p className="project-path"><PathView path={item.path}/></p><span>{item.activations.length.toLocaleString(t.locale)}{" "}<UiMark/>{" "}{p.active}</span></div><Badge variant="outline" data-testid="project-state" title={item.state==="no_lock"?p.emptyActivationHelp:undefined}>{item.state in p?p[item.state as keyof typeof p]:item.state}</Badge></button>):<EmptyNotice title={p.empty} body={p.emptyBody}><Button variant="outline" onClick={()=>void choose()}>{p.choose}</Button></EmptyNotice>}</section>
   <section className="project-details">{project?<>
    <div className="project-heading"><div><h2 dir="auto">{visibleName(project.name)}</h2><p className="project-path"><PathView path={project.path}/></p></div><Badge variant="secondary">{p.bundle}: <bdi>{project.bundle||p.noBundle}</bdi></Badge></div>
    <CodeNotices codes={project.diagnostic_codes} locale={t.locale}/>
    <NetworkPanel key={project.path} project={project.path} revision={spreadRevision+networkRevision} t={t}/>
    <div className="project-actions"><Button variant="outline" data-testid="activate-project" disabled={!['ok','no_lock'].includes(project.state)} onClick={()=>setOperation({action:"use"})}><Plus/>{p.activate}</Button><Button variant="outline" data-testid="apply-project-bundle" disabled={!['ok','no_lock'].includes(project.state)} onClick={()=>setOperation({action:"use",bundle:true})}><Package/>{p.applyBundle}</Button></div>
    {recentImport?.project===project.path&&<Button variant="outline" data-testid="classify-project-import"
     onClick={()=>setClassifyImported(recentImport.ids)}>{t.locale==="ar"?"صنّف المهارات المستوردة":"Classify imported skills"}</Button>}
    {canOfferImport&&<section className="project-import-offer" aria-label={p.reviewLocal} data-testid="project-import-offer">
     <p role="status">{t.locale==="ar"?`وجدنا ${count} مهارة في هذا المشروع`:`Local skills found in this project: ${count}`}</p>
     <div className="button-row">
      <Button data-testid="review-project-skills" disabled={loading}
       onClick={()=>setScan(importRoots)}>{p.reviewLocal}</Button>
      <Button variant="ghost" data-testid="skip-project-skills" onClick={()=>skipImport(project.path)}>{p.skipLocal}</Button>
     </div>
    </section>}
    <div className="project-section-title"><h3>{p.active}</h3>{project.activations.length>0&&<Button variant="ghost" size="sm" data-testid="unuse-all" onClick={()=>setOperation({action:"unuse",ids:Array.from(new Set(project.activations.map(a=>a.id)))})}><Unlink/>{p.removeAll}</Button>}</div>
    <div className="activation-list" data-testid="project-activations">{project.activations.length?project.activations.map(a=><article className="activation-row" key={`${a.agent}-${a.id}`} data-testid={`activation-${a.agent}-${a.id}`} data-state={a.state}><div className="activation-top"><strong dir="auto">{visibleName(a.name)}</strong><Badge variant="outline">{a.agent==="claude"?t.claude:a.agent==="cursor"?t.cursor:t.codex}</Badge><span className={`project-state state-${a.state}`} title={reasonText(a.reason_code,t.locale)}>{a.state in p?p[a.state as keyof typeof p]:a.state}</span></div><div className="activation-meta"><span>{a.mode==="link"?<Link2/>:<Copy/>}{a.mode==="link"?p.link:p.copy}{" "}<UiMark/>{" "}{a.invocation==="manual"?p.manual:p.auto}</span><Button variant="ghost" size="sm" data-testid={`unuse-${a.agent}-${a.id}`} onClick={()=>setOperation({action:"unuse",id:a.id,agent:a.agent})}><Unlink/>{p.remove}</Button></div><p className="project-path"><PathView path={a.target} project={project.path}/></p>{a.agent==="cursor"&&<p className="project-help" data-testid="cursor-editor-support">{p.cursorSupport}</p>}{a.target.includes("/.agents/skills/")&&<p className="project-help" data-testid="shared-agent-path"><bdi dir="ltr">.agents/skills</bdi>{" "}<UiMark/>{" "}{p.sharedPath}</p>}{a.state!=="current"&&<p className="notice" dir="auto">{reasonText(a.reason_code,t.locale)}</p>}</article>):<p className="project-empty" data-testid="project-empty-activations">{p.no_lock}. {p.emptyActivationHelp}</p>}</div>
    <ProjectHealth key={project.path} project={project.path} registered={project.registered} changes={changes} t={t}/>
    {matching.length>0&&<section aria-label={p.linkedLocal} data-testid="project-linked-skills">
     <div className="project-section-title"><h3>{p.linkedLocal}</h3></div>
     <div>{matching.map(item=>localSkill(item,item.entry.skill_id))}</div>
    </section>}
    <div className="project-section-title"><h3>{p.local}</h3>{project.local.length>0&&<Button variant="outline" size="sm" data-testid="adopt-project" onClick={()=>setOperation({action:"adopt"})}><ArrowRightLeft/>{p.adopt}</Button>}</div>
    <p className="project-help">{p.localNote}</p>
    <div className="local-list">{unmanaged.length?unmanaged.map(item=>localSkill(item)):
     <p className="project-empty">{p.noLocal}</p>}</div>
   </>:<EmptyNotice title={p.select} body={p.selectBody}/>}</section>
  </div>
  </>}
  {scan&&<ScanDialog t={t} roots={scan} onScanned={()=>{}} onClose={()=>setScan(null)}
   onImported={async (committed,ids)=>{
    if(ids.length&&project)setRecentImport({project:project.path,ids});
    setScan(null);
    onImported(committed);
    await refresh();
   }}/>}
  {classifyImported&&<ClassifyDialog t={t} importedIds={classifyImported} onClose={()=>setClassifyImported(undefined)} onSaved={(report,approvalUndone)=>onImported(report.committed&&afterClassification(report,approvalUndone)!=="undone")}/>}
  {operation&&project&&<ProjectDialog t={t} project={project.path} operation={operation} onClose={()=>{setOperation(null);setNetworkRevision(r=>r+1);}} onSaved={async()=>{setNotice(true);setChanges(n=>n+1);await refresh();}}/>}
 </div>;
}
function ProjectDialog({t,project,operation,onClose,onSaved}:{t:Text;project:string;operation:Operation;onClose:()=>void;onSaved:()=>Promise<void>}) {
 const p=projectMessages[t.locale as "ar"|"en"];
 const [skills,setSkills]=useState<Skill[]>([]),[bundles,setBundles]=useState<Bundle[]>([]),[ids,setIds]=useState<string[]>(operation.id?[operation.id]:(operation.ids||[]));
 const [bundle,setBundle]=useState(""),[agent,setAgent]=useState(operation.agent||"claude"),[selectedMode,setSelectedMode]=useState<string|null>(null),[secondary,setSecondary]=useState<string[]>([]);
 const [network,setNetwork]=useState<NetworkProject|null>(null);
 const networkRevision=useRef(0);
 const mode=activationMode(network,selectedMode);
 const contentRef=useRef<HTMLDivElement>(null);
 const [preview,setPreview]=useState<ProjectPreview|null>(null),[error,setError]=useState<CoreError|null>(null),[busy,setBusy]=useState(false);
 const [phase,setPhase]=useState<ProjectPhase>("idle");
 const phaseRef=useRef(phase);
 function updatePhase(next:typeof phase){phaseRef.current=next;setPhase(next);}
 const running=phase==="running"||phase==="committing",committing=phase==="committing";
 const mounted=useRef(true),cancelRequested=useRef(false);
 const [acknowledgeRisk,setAcknowledgeRisk]=useState(false);
 const ar=t.locale==="ar";
 const selectedBundle=bundles.find(item=>item.name===bundle);
 useEffect(()=>{
  let active=true;
  const revision=++networkRevision.current;
  void projectApi.network(project).then(status=>{
   if(active&&revision===networkRevision.current)setNetwork(status);
  }).catch(()=>{}); // The preview still checks consent and allows recovery from a failed lookup.
  return()=>{active=false;};
 },[project]);
 useEffect(()=>{mounted.current=true;void Promise.all([api.catalog({query:"",category:null,audit:null,agent:null,state:null,pinned:false}),api.bundles()]).then(([catalog,b])=>{if(mounted.current){setSkills(catalog.items.map(i=>i.skill));setBundles(b);}}).catch(e=>setError(asError(e)));return()=>{mounted.current=false;};},[]);
 function request(status:NetworkProject|null):ProjectRequest {
  return operation.action==="use"?{action:"use",project,selections:operation.bundle?[bundle]:ids,agent,mode:activationMode(status,selectedMode),include_secondary:secondary}:operation.action==="unuse"?{action:"unuse",project,ids,agent:operation.agent||"all"}:{action:"adopt",project,agent};
 }
 const title=operation.action==="unuse"?p.unuseTitle:operation.action==="adopt"?p.adoptTitle:operation.bundle?p.bundleTitle:p.activateTitle;
 async function inspect(status:NetworkProject|null){
  setAcknowledgeRisk(false);setBusy(true);setError(null);
  try{const plan=await projectApi.preview(request(status));if(mounted.current)setPreview(plan);}
  catch(e){if(mounted.current)setError(asError(e));}
  finally{if(mounted.current)setBusy(false);}
 }
 const consent=needsConsent(network,error)&&!preview&&!running;
 async function acceptNetwork(){
  setBusy(true);setError(null);
  try{
   const status=await projectApi.acceptNetwork(project);
   if(!mounted.current)return;
   ++networkRevision.current;
   setNetwork(status);
   await inspect(status);
  }catch(e){if(mounted.current){setError(asError(e));setBusy(false);}}
 }
 function cancel(){
  const action=projectCloseAction(phaseRef.current);
  if(action==="cancel"){cancelRequested.current=true;setError(null);}
  if(action==="close")onClose();
 }
 async function apply(){
  if(!preview||phaseRef.current!=="idle")return;
  updatePhase("starting");setBusy(true);setError(null);cancelRequested.current=false;
  try{
   await projectApi.start(preview.request,preview.token,acknowledgeRisk);
   if(!mounted.current)return;
   updatePhase("running");
   const status=await followProjectJob(projectApi,{
    active:()=>mounted.current,
    cancelRequested:()=>cancelRequested.current,
    onCommitting:value=>updatePhase(value?"committing":"running"),
    onCancelError:e=>{
     // Retry only on another user request, never on every status poll.
     cancelRequested.current=false;
     if(mounted.current)setError(asError(e));
    },
    wait:()=>new Promise<void>(resolve=>setTimeout(resolve,100)),
   });
   if(!status||!mounted.current)return;
   if(status.error){
    if(cancelRequested.current&&status.error.code==="PROJECT_CANCELLED"){onClose();return;}
    throw status.error;
   }
   await onSaved();
   onClose();
  }catch(e){if(mounted.current){setError(asError(e));setPreview(null);}}
  finally{if(mounted.current){setBusy(false);updatePhase("idle");}}
 }
 // When the preview or an error replaces the button that asked for it, focus
 // moves to the dialog: otherwise it landed on the page, the dialog or the
 // reused Confirm button depending on timing (Mac gallery review, 2026-11-27).
 useEffect(()=>{if(preview||error)contentRef.current?.focus({preventScroll:true});},[preview,error]);
 return <Dialog open onOpenChange={open=>{if(!open)cancel();}}><DialogContent ref={contentRef} className="project-dialog" closeLabel={t.close} showCloseButton={!busy}><DialogHeader><DialogTitle>{title}</DialogTitle><DialogDescription>{p.external}</DialogDescription></DialogHeader><p className="project-path project-confirm-path"><PathView path={project}/></p>
  {error&&<ErrorNotice error={error} t={t}/>}
  {consent&&<section className="notice network-consent" role="region" aria-label={p.networkTitle} data-testid="network-consent"><h3>{p.networkTitle}</h3><p dir="auto">{p.networkBody.replace("{volume}",network?.volume??p.networkVolume)}</p></section>}
  {!preview&&!running&&<div className="project-form">
   {operation.action!=="unuse"&&<label>{t.agent}<Choice testId="project-agent" label={t.agent} value={agent} onChange={setAgent} options={[{value:"claude",label:t.claude},{value:"codex",label:t.codex},{value:"cursor",label:t.cursor},{value:"all",label:p.all}]}/></label>}
   {(agent==="cursor"||agent==="all")&&<p className="project-help" data-testid="cursor-editor-support">{p.cursorSupport}</p>}{(agent==="cursor"||agent==="codex"||agent==="all")&&<p className="project-help" data-testid="shared-agent-path"><bdi dir="ltr">.agents/skills</bdi>{" "}<UiMark/>{" "}{p.sharedPath}</p>}{operation.action==="use"&&<><label>{p.mode}<Choice testId="project-mode" label={p.mode} value={mode} onChange={setSelectedMode} options={[{value:"link",label:p.link,disabled:network?.vault_copy_only},{value:"copy",label:p.copy}]}/></label>{linkWarning(network,mode)&&<p className="notice" role="status" data-testid="network-link-warning">{p.networkLinkWarning}</p>}{operation.bundle?<><label>{p.bundle}<Choice testId="project-bundle" label={p.bundle} value={bundle} onChange={value=>{setBundle(value);setSecondary([]);}} options={bundles.map(b=>({value:b.name,label:b.title}))}/></label>{selectedBundle&&<div data-testid="bundle-risk-summary">
     {!!selectedBundle.risky_members&&<p>{ar?"عدد المهارات مرتفعة المخاطر":"Risky skills"}{" "}<UiMark/>{" "}{selectedBundle.risky_members}</p>}
     {selectedBundle.skills.filter(member=>member.role==="primary").map(member=><p key={member.id}><bdi>{member.id}</bdi> {member.audit_level==="risky"&&<Badge variant="outline">{t.risky}</Badge>}</p>)}
    </div>}<p className="project-help">{p.secondaryHint}</p>{bundles.find(b=>b.name===bundle)?.skills.filter(s=>s.role==="secondary").map(s=><label className="project-check" key={s.id}><Checkbox data-testid={`secondary-${s.id}`} checked={secondary.includes(s.id)} onCheckedChange={checked=>setSecondary(old=>checked?[...old,s.id]:old.filter(id=>id!==s.id))}/><span><bdi>{s.id}</bdi>{" "}<UiMark/>{" "}{p.manual} {s.audit_level==="risky"&&<Badge variant="outline">{t.risky}</Badge>}</span></label>)}</>:<fieldset><legend>{p.selection}</legend><div className="project-skill-options">{skills.map(s=><label className="project-check" key={s.id}><Checkbox data-testid={`select-${s.id}`} checked={ids.includes(s.id)} onCheckedChange={checked=>setIds(old=>checked?[...old,s.id]:old.filter(id=>id!==s.id))}/><span dir="auto">{visibleName(s.name)}</span><Badge variant="outline">{s.audit_level in t?t[s.audit_level as keyof Text]:s.audit_level}</Badge></label>)}</div></fieldset>}</>}
  </div>}
  {preview&&<div className="project-plan" data-testid="project-preview">{preview.risky.length>0&&<section data-testid="project-risk-review" className="notice">
   <h3>{ar?"مهارات مرتفعة المخاطر":"Risky skills"}</h3>
   {preview.risky.map(risk=><article key={risk.id}>
     <p><bdi>{risk.id}</bdi>{" "}<UiMark/>{" "}{risk.role==="primary"?t.primary:risk.role==="secondary"?t.secondary:t.risky}</p>
     {risk.rules_version!==null&&<p>{ar?"إصدار قواعد التدقيق":"Audit rules version"}: <bdi>{risk.rules_version}</bdi></p>}
     {risk.details.length>0?<AuditDetails audit={{level:"risky",rules_version:risk.rules_version??0,findings:[],details:risk.details}} t={t}/>:<p>{ar?"تعذر التحقق من التدقيق المحفوظ.":"The saved audit could not be verified."}</p>}
   </article>)}
   <label className="project-check"><Checkbox data-testid="acknowledge-project-risk" checked={acknowledgeRisk} onCheckedChange={value=>setAcknowledgeRisk(value===true)}/><span>{ar?"راجعت أسباب الخطر وأوافق على تفعيل المهارات المحددة.":"I reviewed the risks and approve activating these skills."}</span></label>
   </section>}<h3>{p.destinations}</h3>{linkWarning(network,preview.changes.some(change=>change.mode==="link")?"link":"copy")&&<p className="notice" role="status" data-testid="network-link-warning-preview">{p.networkLinkWarning}</p>}{!preview.changed&&<p>{p.noChanges}</p>}{preview.changes.map((change,i)=><article key={i} className="plan-change"><div><bdi>{change.id}</bdi>{change.agent&&<Badge variant="outline">{change.agent}</Badge>}{change.mode&&<Badge variant="secondary">{change.mode==="link"?p.link:p.copy}{" "}<UiMark/>{" "}{change.invocation==="manual"?p.manual:p.auto}</Badge>}{!change.changed&&<span>{p.unchanged}</span>}</div>{change.changed&&change.id&&change.agent&&<LoadLine id={change.id} agent={change.agent} t={t}/>}<PathView path={change.target} project={project}/>{change.source&&<p>{p.from}: <PathView path={change.source}/></p>}</article>)}{preview.candidates.map(c=><article className="plan-candidate" key={c.target}><strong>{c.eligible?p.eligible:p.preserved}</strong><p><PathView path={c.target} project={project}/></p><p dir="auto">{reasonText(c.reason_code,t.locale)}</p>{c.content_hash&&<p dir="ltr">{c.content_hash}</p>}{c.link_to&&<p><UiMark symbol="→"/> <PathView path={c.link_to}/></p>}</article>)}{preview.gitignore_suggestions.length>0&&<div className="gitignore-note" data-testid="gitignore-suggestions"><h3>{p.gitignore}</h3><p>{p.gitignoreNote}</p>{preview.gitignore_suggestions.map(pattern=><PathView key={pattern} path={pattern}/>)}</div>}<CodeNotices codes={preview.diagnostic_codes} locale={t.locale}/><p className="reload-note" data-testid="reload-skills">{p.reload}</p></div>}
  {busy&&<div role="status"><p>{committing?p.committing:p.planning}</p><Progress aria-label={t.progress}/></div>}
  <DialogFooter><Button variant="outline" data-testid="cancel-project" disabled={projectCloseAction(phase)==="blocked"} onClick={cancel}>{t.cancel}</Button>{consent?<Button data-testid="accept-network-project" disabled={busy} onClick={()=>void acceptNetwork()}>{p.networkAccept}</Button>:preview?<Button data-testid="confirm-project" disabled={busy||!preview.changed||(preview.risky.length>0&&!acknowledgeRisk)} onClick={()=>void apply()}>{p.confirm}</Button>:<Button data-testid="preview-project" disabled={busy||(operation.action==="use"&&(operation.bundle?!bundle:!ids.length))} onClick={()=>void inspect(network)}>{p.preview}</Button>}</DialogFooter>
 </DialogContent></Dialog>;
}

/** 0.8 phase 1: a project on a network volume. Shows the volume and the
 * consent, which the user can withdraw here; the next write asks again. */
function NetworkPanel({project,revision,t}:{project:string;revision:number;t:Text}){
 const p=projectMessages[t.locale as "ar"|"en"];
 const [status,setStatus]=useState<NetworkProject|null>(null),[busy,setBusy]=useState(false),[error,setError]=useState<CoreError|null>(null);
 // A status that cannot be read (a moved or missing project) shows nothing
 // here: the project page already reports the project's state.
 useEffect(()=>{let active=true;void projectApi.network(project).then(report=>{if(active)setStatus(report);}).catch(()=>{if(active)setStatus(null);});return()=>{active=false;};},[project,revision]);
 async function revoke(){setBusy(true);setError(null);try{setStatus(await projectApi.revokeNetwork(project));}catch(e){setError(asError(e));}finally{setBusy(false);}}
 if(!status?.network)return null;
 return <section className="project-network" aria-label={p.networkTitle} data-testid="project-network" data-consented={status.consented}>
  <div className="project-section-title"><h3>{p.networkTitle}</h3><Badge variant="outline">{p.networkVolume}{" "}<UiMark/>{" "}<bdi dir="ltr">{status.volume}</bdi></Badge></div>
  {error&&<ErrorNotice error={error} t={t}/>}
  <p className="project-help" dir="auto">{p.networkBody.replace("{volume}",status.volume??p.networkVolume)}</p>
  {status.consented&&<div className="button-row"><p role="status">{p.networkConsented}</p><Button variant="outline" size="sm" data-testid="revoke-network-project" disabled={busy} onClick={()=>void revoke()}>{p.networkRevoke}</Button></div>}
 </section>;
}

/** 0.6 C18: the preview's status line for one change whose load status is
 * not «يُحمَّل». A hint only: it never blocks the confirmation. */
function LoadLine({id,agent,t}:{id:string;agent:string;t:Text}){
 const h=healthText(t.locale);
 const [rows,setRows]=useState<LoadRow[]|null>(null);
 useEffect(()=>{let active=true;void api.skillLoad(id,agent).then(data=>{if(active)setRows(data);}).catch(()=>{if(active)setRows([]);});return()=>{active=false;};},[id,agent]);
 const warning=rows&&previewWarning(rows,agent);
 if(!warning)return null;
 return <p className="load-line" role="status" data-testid="preview-load-line" data-skill={id} data-agent={agent} data-status={warning.status}>{h.previewLine}{" "}<UiMark/>{" "}{h[warning.status]}{warning.rules.map(rule=><span key={rule}>{" "}<UiMark/>{" "}<bdi className="rule-id">{rule}</bdi>{" "}{ruleText(rule,t.locale)}</span>)}</p>;
}
