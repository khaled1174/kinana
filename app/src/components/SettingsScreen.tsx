import { UiMark, MarkedLabel } from "./UiMark";
import {useCallback,useEffect,useRef,useState} from "react";
import {open} from "@tauri-apps/plugin-dialog";
import {FolderOpen,Plus,Database,ShieldCheck,GitBranch,RefreshCw,Check,RotateCcw,ArrowRight,ArrowLeft,Settings2,Terminal} from "lucide-react";
import {api,settingsApi,asError,type Settings,type SettingsAction,type SettingsPlan,type CoreError,type Doctor,type Skill,type Definitions} from "../bridge";
import type {Text} from "../i18n";
import {settingsMessages} from "../settings-i18n";
import {projectMessages} from "../project-i18n";
import {reasonText} from "../reasons";
import {Button} from "./ui/button";
import {Input} from "./ui/input";
import {Textarea} from "./ui/textarea";
import {Checkbox} from "./ui/checkbox";
import {Badge} from "./ui/badge";
import {Progress} from "./ui/progress";
import {Tabs,TabsList,TabsTrigger,TabsContent} from "./ui/tabs";
import {Dialog,DialogContent,DialogHeader,DialogTitle,DialogDescription,DialogFooter} from "./ui/dialog";
import {Choice,ErrorNotice,labelFor} from "./common";
import {skillCount} from "../lib/presentation";
import {upgradeRows,type RulesUpgrade} from "../lib/audit-rules";
import {reviewRequested} from "../lib/review-request";
import {followSettingsJob,type SettingsJobStatus} from "../lib/settings-job";
import {afterClassification} from "../lib/classification";
import {CodeNotices} from "./CodeNotices";
import {PathView} from "./PathView";

import {ClassifyDialog,type ClassifySelection} from "./ClassifyDialog";
import {TaxonomySettings} from "./TaxonomySettings";
import {taxonomyDraftChanged} from "../lib/taxonomy-draft";
import {PiSettingsSection,PiListProvider,PiModelFields,emptyPi} from "./PiSettings";
import {piFieldsShown} from "../lib/pi-choice";
import {AgentScanSources} from "./AgentScanSources";import {claudeFieldsState,piModelNote,PI_SECTION_ID,sectionButtonHandlers} from "../lib/claude-choice";import {ScanDialog} from "./ScanDialog";
import {agentChoiceState,piAvailableNote,showPiAvailableNote,unsavedAgentText} from "../lib/classify-agent";
function lines(value:string){return value.split(/\r?\n/).map(s=>s.trim()).filter(Boolean);}
function settingsFields(settings?: Settings) {
  const config = settings?.config;
  const claude = config?.classification_claude ?? {model: "", effort: ""};
  const definitions: Definitions = config?.definitions ?? {};
  const knownModel = ["sonnet", "haiku", "opus"].includes(claude.model);
  return {
    path: settings?.vault ?? "",
    agent: config?.classification_agent || "claude",
    categories: config?.categories.join("\n") ?? "",
    roots: config?.scan_paths.join("\n") ?? "",
    privacy: config?.record_found_in !== false,
    definitions,
    rulesText: null as string | null,
    pi: {...emptyPi, ...config?.classification_pi},
    remote: settings?.remote ?? "",
    autoApprove: config?.auto_approve_descriptions ?? false,
    claude,
    claudeModelKind: !claude.model ? "default" : knownModel ? claude.model : "custom",
  };
}
const delay=(ms:number)=>new Promise(resolve=>setTimeout(resolve,ms));
export function SettingsScreen({t,firstRun=false,openRouter=0,openAudit=0,routerOpened=0,auditOpened=0,onReviewOpened,onSettingsAway,onChanged,onFinished}:{t:Text;firstRun?:boolean;openRouter?:number;openAudit?:number;routerOpened?:number;auditOpened?:number;onReviewOpened?:(kind:"router"|"audit")=>void;onSettingsAway?:(status:SettingsJobStatus)=>void;onChanged:(committed:boolean)=>void;onFinished:()=>void}) {
 const p=settingsMessages[t.locale as "ar"|"en"];
 const [settings,setSettings]=useState<Settings>(),[error,setError]=useState<CoreError>(),[action,setAction]=useState<SettingsAction|null>(null),[notice,setNotice]=useState(false),[canUndo,setCanUndo]=useState(false);
 const [fields,setFields]=useState(()=>settingsFields());
 const {path,agent,categories,roots,privacy,definitions,rulesText,pi,remote,claude,claudeModelKind,autoApprove}=fields;
 function edit(change:Partial<typeof fields>){
  setNotice(false);
  setFields(current=>({...current,...change}));
 }
 const [doctor,setDoctor]=useState<Doctor>(),[checking,setChecking]=useState(false),[wizard,setWizard]=useState(firstRun),[step,setStep]=useState(1),[scan,setScan]=useState<string[]|null>(null),[classifying,setClassifying]=useState<ClassifySelection|null>(null),[skills,setSkills]=useState<Skill[]>([]),[selectedSkill,setSelectedSkill]=useState("");
 const [locationCodes,setLocationCodes]=useState<string[]>([]);const [locationFor,setLocationFor]=useState<string|null>(null);
 const [pendingCount,setPendingCount]=useState(0);
 const [recentImport,setRecentImport]=useState<string[]>([]);
 // The launch alert after the app moved opens the same router preview as the button below: nothing is written without its confirmation.
 useEffect(()=>{if(reviewRequested(openRouter,routerOpened)){setAction({kind:"install_router"});onReviewOpened?.("router");}},[openRouter]);
 // The start prompt for older audit rules opens the same preview as the Maintenance button.
 useEffect(()=>{if(reviewRequested(openAudit,auditOpened)){setAction({kind:"refresh_audit"});onReviewOpened?.("audit");}},[openAudit]);
 const refresh=useCallback(async()=>{try{const data=await settingsApi.read();setSettings(data);setFields(settingsFields(data));setError(data.first_run&&!data.path_conflict?undefined:data.error||undefined);if(data.config){const catalog=await api.catalog({query:"",category:null,audit:null,agent:null,state:null,pinned:false});setSkills(catalog.items.map(i=>i.skill));setPendingCount(catalog.items.filter(i=>i.classified_by==="pending").length);}}catch(e){setError(asError(e));}},[]);
 useEffect(()=>{void refresh();},[refresh]);
 // `locationFor` names the path whose location check finished; the screen is
 // aria-busy until it equals the field, so readers and tests see one settled state.
 useEffect(()=>{let active=true;setLocationCodes([]);if(!path.trim()){setLocationFor(path);return()=>{active=false;};}const timer=setTimeout(()=>{void settingsApi.location(path).then(codes=>{if(active){setLocationCodes(codes);setLocationFor(path);}}).catch(()=>{if(active){setLocationCodes([]);setLocationFor(path);}});},150);return()=>{active=false;clearTimeout(timer);};},[path]);
 async function choosePath(){try{const value=await open({directory:true,multiple:false,title:p.vaultPath});if(typeof value==="string")edit({path:value});}catch(e){setError(asError(e));}}
 async function addRoot() {
  try {
   const value=await open({directory:true,multiple:true,title:p.scanPaths});
   if (!value) return;
   const selected=typeof value==="string"?[value]:value;
   setNotice(false);
   setFields(current=>({...current,roots:[...lines(current.roots),...selected].join("\n")}));
  } catch(e) {setError(asError(e));}
 }
 async function saved(completed:SettingsAction,committed:boolean){
  const formattingOnly=completed.kind==="save" && rulesText!==null && !committed;
  if(!formattingOnly)setCanUndo(committed);
  setNotice(true);setDoctor(undefined);await refresh();
  if(!formattingOnly)onChanged(committed);
  if(wizard&&(completed.kind==="initialize"||completed.kind==="select_vault"))setStep(2);
 }
 async function undo(){try{await api.undo();setCanUndo(false);setNotice(true);await refresh();onChanged(false);}catch(e){setError(asError(e));}}
 async function check(){setChecking(true);try{setDoctor(await settingsApi.doctor());}catch(e){setError(asError(e));}finally{setChecking(false);}}
 const agents=<>{settings?.migration_required&&<p className="notice" role="status" data-testid="migration-required">{reasonText("MIGRATION_REQUIRED",t.locale)}</p>}<p className="settings-help">{p.agentNote}</p><div className="agent-settings">{settings?.agents.map(a=><article key={a.name}><Terminal/><div><strong>{a.name==="claude"?t.claude:a.name==="cursor"?t.cursor:t.codex}</strong>{a.name==="cursor"&&<p className="settings-help" data-testid="cursor-editor-support">{projectMessages[t.locale as "ar"|"en"].cursorSupport}</p>}<p><PathView path={a.global_skills}/></p></div><Badge variant={a.available?"secondary":"outline"}>{a.available?p.available:p.unavailable}</Badge></article>)}</div></>;
 const vaultForm=<div className="settings-fields"><label>{p.vaultPath}<div className="settings-input-row"><Input data-testid="settings-vault-path" disabled={!settings} value={path} onChange={e=>edit({path:e.target.value})} dir="ltr"/><Button variant="outline" aria-label={p.choose} onClick={()=>void choosePath()}><FolderOpen/></Button></div></label><p className="settings-help">{p.localOnly}{" "}<UiMark/>{" "}{p.readonly}</p><div role="status" aria-live="polite" data-testid="vault-location-warnings"><CodeNotices codes={locationCodes} locale={t.locale}/></div><div className="button-row"><Button variant="outline" data-testid="settings-select-vault" onClick={()=>setAction({kind:"select_vault",path})}>{p.selectExisting}</Button>{wizard&&<Button data-testid="settings-initialize" onClick={()=>setAction({kind:"initialize",path})}>{p.initialize}</Button>}</div></div>;
 const ar=t.locale==="ar";
 const defaultClaudeLabel=ar?"افتراضي Claude Code":"Claude Code default";
 const modelLabel=ar?"موديل Claude":"Claude model";
 const effortLabel=ar?"جهد Claude":"Claude effort";
 const fullNameLabel=ar?"اسم الموديل الكامل":"Full model name";
 // r4: the choice reaches classification only once it is saved in box.toml
 // through the usual preview and confirmation. Until then the screen says so,
 // offers the save next to the fields and holds the classify buttons
 // (owner's r3 test: the choice was never saved and Opus ran).
 const savedClaude=settings?.config?.classification_claude??{model:"",effort:""};
 // rc3 (owner, 2026-11-29): Pi never receives the Claude model or effort,
 // so with Pi chosen the fields give way to Pi's own pickers (0.7 item 2)
 // and a button to the Pi section; hidden, they block nothing and a save
 // keeps the saved choice.
 const claudeState=claudeFieldsState({agent,kind:claudeModelKind,claude,saved:savedClaude,configured:!!settings?.config});
 const claudeUnsaved=claudeState.unsaved;
 // rc4 (owner, 2026-11-30, KIN-19): the classify buttons run the saved agent
 // (bridge.rs `chosen_agent`), so an unsaved agent or Pi choice on screen holds
 // them until a save, instead of running another agent than the one shown.
 const savedAgent=settings?.config?.classification_agent||"claude";
 const savedPi={...emptyPi,...(settings?.config?.classification_pi??{})};
 const agentState=agentChoiceState({agent,savedAgent,pi,savedPi,configured:!!settings?.config});
 const savedAutoApprove=settings?.config?.auto_approve_descriptions??false;
 const autoApproveUnsaved=!!settings?.config&&autoApprove!==savedAutoApprove;
 const taxonomyUnsaved=!!settings?.config&&(rulesText!==null||taxonomyDraftChanged(lines(categories),definitions,settings.config));
 const hiddenClaudeDraft=!claudeState.shown&&claudeFieldsState({agent:"claude",kind:claudeModelKind,claude,saved:savedClaude,configured:!!settings?.config}).unsaved;
 const otherDraft=!!settings?.config&&(path!==settings.vault||remote!==(settings.remote??"")||
   privacy!==(settings.config.record_found_in!==false)||roots!==(settings.config.scan_paths??[]).join("\n"));
 const classifyWaits=claudeUnsaved||hiddenClaudeDraft||agentState.unsaved||autoApproveUnsaved||taxonomyUnsaved||otherDraft;
 const claudeIncomplete=claudeState.incomplete;
 const note=piModelNote[ar?"ar":"en"];
 // 0.7 item 1: a native button styled as a link; click, Enter and Space go
 // to the Pi section and focus its heading, and the URL hash stays as it is.
 const goToPi=sectionButtonHandlers(()=>document.getElementById(PI_SECTION_ID),()=>!!window.matchMedia?.("(prefers-reduced-motion: reduce)").matches);
 const claudeValue=(value:string)=>value||defaultClaudeLabel;
 const saveAction=(nextAgent:string=agent):SettingsAction=>({kind:"save",classification_agent:nextAgent,categories:lines(categories),scan_paths:lines(roots),record_found_in:privacy,definitions,pi,claude:claudeState.save,auto_approve_descriptions:autoApprove});
 const changePi=(pi:typeof fields.pi)=>edit({pi,agent:!pi.enabled&&agent==="pi"?"auto":agent});
 const claudeFields=piFieldsShown(agent)?<div className="settings-fields" data-testid="settings-pi-fields"><PiModelFields t={t} value={pi} onChange={changePi} ids="settings-pi-" place="agent"/><p className="settings-help" data-testid="settings-claude-pi-note">{note.text}{" "}<button type="button" className="settings-link" data-testid="settings-claude-pi-link" onClick={goToPi.onClick} onKeyDown={goToPi.onKeyDown}>{note.link}</button></p></div>:<div className="settings-fields">
  <Choice testId="settings-claude-model" label={modelLabel} value={claudeModelKind}
   options={[{value:"default",label:defaultClaudeLabel},...["sonnet","haiku","opus"].map(value=>({value,label:value})),{value:"custom",label:fullNameLabel}]}
   onChange={value=>{
    edit({claudeModelKind:value,claude:{...claude,model:value==="custom" || value==="default" ? "" : value}});
   }}/>
  {claudeModelKind==="custom"&&<label>{fullNameLabel}<Input data-testid="settings-claude-custom-model" dir="ltr" maxLength={128}
   value={claude.model} onChange={e=>edit({claude:{...claude,model:e.target.value}})}/></label>}
  <Choice testId="settings-claude-effort" label={effortLabel} value={claude.effort||"default"}
   options={[{value:"default",label:defaultClaudeLabel},...["low","medium","high","xhigh","max"].map(value=>({value,label:value}))]}
   onChange={value=>edit({claude:{...claude,effort:value==="default" ? "" : value}})}/>
  {settings?.config&&<div className={claudeUnsaved?"claude-save-state classification-warning":"claude-save-state"} role="status" aria-live="polite" data-testid="settings-claude-status" data-state={claudeUnsaved?"unsaved":"saved"}>
   {claudeUnsaved?<p>{ar?"لم يُحفظ اختيار Claude بعد، والتصنيف يستخدم المحفوظ — ":"Your Claude choice is not saved yet. Classification uses the saved one — "}{modelLabel}: <bdi dir="auto">{claudeValue(savedClaude.model)}</bdi>{" "}<UiMark/>{" "}{effortLabel}: <bdi dir="auto">{claudeValue(savedClaude.effort)}</bdi></p>
    :<p>{ar?"محفوظ في إعدادات المخزن — ":"Saved in the vault settings — "}{modelLabel}: <bdi dir="auto">{claudeValue(savedClaude.model)}</bdi>{" "}<UiMark/>{" "}{effortLabel}: <bdi dir="auto">{claudeValue(savedClaude.effort)}</bdi></p>}
   {claudeUnsaved&&<Button size="sm" data-testid="settings-claude-save" disabled={claudeIncomplete} onClick={()=>setAction(saveAction())}><Settings2/>{ar?"احفظ اختيار Claude":"Save the Claude choice"}</Button>}
  </div>}
 </div>;
 // r5 (owner, 2026-11-24): approving the proposed descriptions of clean
 // skills after a classification. Saved in box.toml like the Claude choice,
 // with the same "not saved yet" line and save button next to it.
 const autoApproveField=<div className="settings-fields auto-approve-setting">
  <label className="checkbox-label"><Checkbox data-testid="settings-auto-approve" checked={autoApprove} disabled={!settings?.config} onCheckedChange={v=>edit({autoApprove:v===true})}/>{ar?"اعتماد الأوصاف تلقائيًا للمهارات غير مرتفعة المخاطر":"Approve descriptions automatically for skills that are not high risk"}</label>
  <p className="settings-help">{ar?"مطفأ ما لم تشغّله. إذا شغّلته: بعد التصنيف تُعتمد الأوصاف المقترحة لمهارات «نظيف» و«يحتاج مراجعة» إذا كانت كل جملة جديدة فيها منسوخة حرفيًا كجملة كاملة من SKILL.md أو references/، في commit واحد يمكن التراجع عنه، وتبقى مهارات «مرتفع المخاطر» بانتظار مراجعتك. وعند إعادة تصنيف مهارة لها وصف معتمد: المقترح المطابق له لا يُنشئ اقتراحًا، والمختلف يُعامل بالقاعدة نفسها.":"Off unless you turn it on. When on: after a classification, the proposed descriptions of skills that are clean or need review are approved, when every new sentence is copied word for word as a whole sentence of SKILL.md or references/, in one commit you can undo; high-risk skills wait for your review. When a skill with an approved description is classified again, a proposal that matches it creates nothing to review, and a different one follows the same rule."}</p>
  {autoApproveUnsaved&&<div className="claude-save-state classification-warning" role="status" data-testid="settings-auto-approve-status" data-state="unsaved"><p>{ar?"لم يُحفظ هذا الاختيار بعد، والتصنيف يستخدم المحفوظ: ":"This choice is not saved yet. Classification uses the saved one: "}{savedAutoApprove?(ar?"مفعّل":"on"):(ar?"مطفأ":"off")}</p><Button size="sm" data-testid="settings-auto-approve-save" disabled={claudeIncomplete} onClick={()=>setAction(saveAction())}><Settings2/>{ar?"احفظ":"Save"}</Button></div>}
 </div>;
 const classifyAllButton=<><div className="button-row">{recentImport.length>0&&<Button variant="outline" data-testid="classify-recent-import" disabled={classifyWaits} onClick={()=>setClassifying({importedIds:recentImport})}>{ar?"صنّف المهارات المستوردة":"Classify imported skills"}</Button>}<Button data-testid="settings-classify-all" disabled={!skills.length||classifyWaits} onClick={()=>setClassifying({all:true})}>{t.classifyAll} ({new Intl.NumberFormat(t.locale).format(skills.length)})</Button>{pendingCount>0?<Button variant="outline" data-testid="settings-classify-pending" disabled={classifyWaits} onClick={()=>setClassifying({pending:true})}>{t.classifyPending} ({new Intl.NumberFormat(t.locale).format(pendingCount)})</Button>:skills.length>0&&<span className="all-classified" role="status" data-testid="settings-all-classified"><MarkedLabel text={t.allClassified}/></span>}</div>{!claudeUnsaved&&agentState.unsaved&&<div className="settings-help classification-warning" role="status" data-testid="settings-classify-agent-unsaved" data-parts={agentState.unsavedParts.join(",")}><p>{unsavedAgentText(savedAgent,t.locale)}</p><Button size="sm" data-testid="settings-agent-save" disabled={claudeIncomplete} onClick={()=>setAction(saveAction())}><Settings2/>{ar?"احفظ":"Save"}</Button></div>}{claudeUnsaved&&<p className="settings-help" data-testid="settings-classify-needs-save">{ar?"احفظ اختيار Claude أولًا ليُستخدم في التصنيف.":"Save the Claude choice first so classification uses it."}</p>}{hiddenClaudeDraft&&<p className="settings-help">{ar?"توجد مسودة في حقول Claude المخفية. ارجع إلى حقول Claude لمراجعتها أو استعد القيم المحفوظة.":"A draft remains in the hidden Claude fields. Return to Claude to review it or restore the saved values."}{" "}<Button size="sm" variant="outline" onClick={()=>edit({claude:savedClaude,claudeModelKind:settingsFields(settings).claudeModelKind})}>{ar?"استعد حقول Claude المحفوظة":"Restore saved Claude fields"}</Button></p>}{otherDraft&&<p role="status" className="settings-help">{ar?"احفظ مسودة إعدادات المخزن أو أعِد الحقول إلى قيمها المحفوظة قبل التصنيف.":"Save your settings draft or restore the saved values before classifying."}</p>}{taxonomyUnsaved&&<p className="settings-help">{ar?"احفظ تغييرات التصنيفات وتعريفاتها قبل التصنيف.":"Save your category and definition changes before classifying."}</p>}{skills.length>0&&<p className="settings-help">{t.classifyAllAgain}</p>}</>;
 const rootsForm=<AgentScanSources t={t} disabled={!settings?.config} roots={roots} onRootsChange={roots=>edit({roots})} onSelectionChange={()=>setNotice(false)} onAddRoot={()=>void addRoot()} onScan={setScan}/>;
 return <div className="settings-screen" aria-busy={!settings||locationFor!==path}>
 {error&&<ErrorNotice error={error} t={t}/>}
 {(notice||canUndo)&&<div className={notice?"save-notice settings-save-notice":"button-row"} role="status">{notice&&<span><Check/>{p.saved}</span>}{canUndo&&<Button variant="ghost" size="sm" data-testid="settings-undo" onClick={()=>void undo()}><RotateCcw/>{p.undo}</Button>}</div>}
 {wizard?<section className="onboarding" data-testid="onboarding"><div className="onboarding-heading"><h2>{p.onboarding}</h2><Badge variant="outline">{step}/6</Badge></div><ol className="wizard-steps">{[p.step1,p.step2,p.step3,p.step4,p.step5,p.step6].map((label,i)=><li key={i} data-current={step===i+1} aria-current={step===i+1?"step":undefined}><span>{i+1}</span>{label}</li>)}</ol>
  <div className="wizard-body">{step===1?vaultForm:step===2?agents:step===3||step===4?rootsForm:step===6?<><p className="settings-help">{p.routerHint}</p><Button variant="outline" data-testid="onboarding-router" onClick={()=>setAction({kind:"install_router"})}><Terminal/>{p.router}</Button></>:<><p className="settings-help">{p.classifyNote}</p><Choice testId="onboarding-classify-skill" label={p.classify} value={selectedSkill} options={skills.map(s=>({value:s.id,label:s.name}))} onChange={id=>{setNotice(false);setSelectedSkill(id);}}/><Button variant="outline" data-testid="onboarding-classify" disabled={!selectedSkill||classifyWaits} onClick={()=>setClassifying({id:selectedSkill})}>{p.classify}</Button>{classifyAllButton}</>}</div>
  <div className="wizard-navigation">{step>1&&<Button variant="outline" onClick={()=>setStep(step===5?3:step-1)}>{p.back}</Button>}{(step===2||step===5||(step===1&&settings?.config&&!settings.path_conflict&&!settings.error&&path===settings.vault))&&<Button data-testid="onboarding-next" onClick={()=>setStep(step+1)}>{p.next}</Button>}{(step===3||step===4)&&<Button variant="ghost" data-testid="onboarding-skip-scan" onClick={()=>setStep(5)}>{p.skip}</Button>}{step===6&&<Button data-testid="onboarding-finish" onClick={()=>{setWizard(false);onFinished();}}>{p.finish}</Button>}{!firstRun&&<Button variant="ghost" onClick={()=>setWizard(false)}>{t.close}</Button>}</div>
 </section>:<Tabs defaultValue="general" className="settings-tabs"><TabsList variant="line"><TabsTrigger value="general" data-testid="settings-tab-general">{p.general}</TabsTrigger><TabsTrigger value="sources" data-testid="settings-tab-sources">{p.sources}</TabsTrigger><TabsTrigger value="maintenance" data-testid="settings-tab-maintenance">{p.maintenance}</TabsTrigger></TabsList>
  <TabsContent value="general"><section className="settings-section"><h2>{p.vaultPath}</h2>{settings&&<p><PathView path={settings.vault}/></p>}{vaultForm}<Button variant="ghost" data-testid="settings-new-vault" onClick={()=>{setWizard(true);setStep(1);}}><Plus/>{p.newVault}</Button></section><section className="settings-section"><h2>{p.engine}</h2><p className="settings-help">{t.connected}{" "}<UiMark/>{" "}<bdi>0.10.0-beta</bdi></p>{agents}</section></TabsContent>
  <TabsContent value="sources"><PiListProvider enabled={pi.enabled}><section className="settings-section"><h2>{p.agent}</h2><Choice testId="settings-agent" label={p.agent} value={agent} options={[{value:"claude",label:t.claude},{value:"auto",label:p.auto},{value:"codex",label:p.codex,disabled:settings?.config?.classification_agent!=="codex"},{value:"pi",label:t.locale==="ar"?"Pi — تجريبي":"Pi — experimental",disabled:!pi.enabled},{value:"keywords",label:p.keywords}]} onChange={agent=>edit({agent})}/><p className="settings-help" data-testid="settings-codex-unsupported">{reasonText("AGENT_CODEX_UNSUPPORTED",t.locale)}</p><p className="settings-help" data-testid="settings-codex-pi">{t.locale==="ar"?"لاشتراك ChatGPT/Codex: فعّل Pi واختر المزوّد openai-codex.":"For a ChatGPT/Codex subscription, enable Pi and choose the openai-codex provider."}</p>{claudeFields}{classifyAllButton}{autoApproveField}</section><PiSettingsSection t={t} value={pi} availableNote={settings?.config&&showPiAvailableNote(pi.enabled,savedAgent)?piAvailableNote(savedAgent,t.locale):undefined} onMakeAgent={()=>setAction(saveAction("pi"))} onChange={changePi}/><section className="settings-section"><h2>{p.autoScanTitle}</h2>{rootsForm}</section><section className="settings-section"><label className="settings-label">{p.categories}<Textarea rows={6} data-testid="settings-categories" disabled={!settings?.config} value={categories} onChange={e=>edit({categories:e.target.value})} dir="auto"/></label><label className="checkbox-label settings-privacy"><Checkbox data-testid="settings-record-locations" checked={privacy} onCheckedChange={v=>edit({privacy:!!v})}/>{p.privacy}</label><p className="settings-help">{p.privacyHint}</p><Button data-testid="settings-save" disabled={!settings?.config || claudeIncomplete} onClick={()=>setAction(saveAction())}><Settings2/>{p.save}</Button></section>{settings?.config&&<TaxonomySettings t={t} categories={lines(categories)} value={definitions} rulesText={rulesText} onChange={edit} disabled={!settings?.config} footer={<Button data-testid="settings-save-definitions" disabled={claudeIncomplete} onClick={()=>setAction(saveAction())}><Settings2/>{p.save}</Button>}/>}</PiListProvider></TabsContent>
  <TabsContent value="maintenance"><section className="settings-section"><h2>{p.index}</h2>{settings&&<PathView path={settings.index}/>}{settings?.backups.length? <div className="settings-backups"><p className="settings-help">{t.locale==="ar"?"نسخ الفهرس المحفوظة:":"Preserved index backups:"}</p>{settings.backups.map(path=><p key={path}><PathView path={path}/></p>)}</div>:null}<div className="settings-action-grid"><Button variant="outline" data-testid="settings-doctor" disabled={checking} onClick={()=>void check()}><ShieldCheck/>{p.diagnose}</Button><Button variant="outline" data-testid="settings-rebuild" onClick={()=>setAction({kind:"rebuild_index"})}><Database/>{p.rebuild}</Button><Button variant="outline" data-testid="settings-router" onClick={()=>setAction({kind:"install_router"})}><Terminal/>{p.router}</Button><Button variant="outline" data-testid="settings-audit" onClick={()=>setAction({kind:"refresh_audit"})}><RefreshCw/>{p.audit}</Button></div>{checking&&<Progress value={null} aria-label={t.progress}/>} {doctor&&<div className="doctor-results" data-testid="doctor-results">{doctor.checks.map(c=><p key={c.name}><span>{p[`doctor_${c.name}` as keyof typeof p]||c.name}</span><Badge variant={c.passed?"secondary":"outline"}>{c.passed?p.passed:p.failed}</Badge></p>)}</div>}</section><section className="settings-section"><h2>{p.remote}</h2><p className="settings-help">{p.remoteHint}</p>{settings?.remote_credentials_redacted&&<p role="status" className="notice">{reasonText("REMOTE_CREDENTIALS_HIDDEN",t.locale)}</p>}<Input data-testid="settings-remote" aria-label={p.url} placeholder={p.url} value={remote} onChange={e=>edit({remote:e.target.value})} dir="ltr"/><Button variant="outline" data-testid="settings-save-remote" disabled={!remote} onClick={()=>setAction({kind:"remote",url:remote})}><GitBranch/>{p.remoteSave}</Button></section></TabsContent>
 </Tabs>}
 {action&&<SettingsConfirm t={t} continueIfUnchanged={(action.kind==="save" && rulesText!==null) || (wizard && step===1 && (action.kind==="select_vault" || action.kind==="initialize"))} action={action} onClose={()=>setAction(null)} onSaved={committed=>saved(action,committed)} onAway={onSettingsAway}/>}
 {scan&&<ScanDialog t={t} roots={scan} onScanned={()=>{if(wizard)setStep(4);}} onClose={()=>{setScan(null);if(wizard&&step===4)setStep(3);}} onImported={async (committed,ids)=>{setScan(null);setRecentImport(ids);setCanUndo(committed);setNotice(true);await refresh();onChanged(committed);if(wizard)setStep(5);}}/>}
 {classifying&&<ClassifyDialog t={t} chooseBatchAgent={wizard&&step===5} {...classifying} onClose={()=>setClassifying(null)} onSaved={(report,approvalUndone)=>{const next=afterClassification(report,approvalUndone);if(next==="refresh"||next==="undone"){setCanUndo(next==="refresh");setNotice(true);onChanged(next==="refresh");void refresh();}}}/>}
 </div>;
}
function SettingsConfirm({t,action,onClose,onSaved,onAway,continueIfUnchanged}:{t:Text;continueIfUnchanged:boolean;action:SettingsAction;onClose:()=>void;onSaved:(committed:boolean)=>Promise<void>;onAway?:(status:SettingsJobStatus)=>void}) {
 const p=settingsMessages[t.locale as "ar"|"en"],alive=useRef(true);const [plan,setPlan]=useState<SettingsPlan>(),[error,setError]=useState<CoreError>(),[loading,setLoading]=useState(false),[running,setRunning]=useState(false),[committing,setCommitting]=useState(false);const cancelled=useRef(false);
 const inspect=useCallback(async()=>{setLoading(true);setError(undefined);try{const report=await settingsApi.preview(action);if(alive.current)setPlan(report);}catch(e){if(alive.current)setError(asError(e));}finally{if(alive.current)setLoading(false);}},[action]);
 useEffect(()=>{alive.current=true;void inspect();return()=>{alive.current=false;};},[inspect]);
 async function close(){if(running){if(await settingsApi.cancel())cancelled.current=true;return;}onClose();}
 async function apply(){if(!plan)return;setLoading(true);setError(undefined);try{await settingsApi.start(plan.action,plan.token);setRunning(true);const followed=await followSettingsJob(settingsApi,{attached:()=>alive.current,wait:()=>delay(80),onStatus:result=>setCommitting(result.committing)});const result=followed.status;if(!followed.attached){if(!cancelled.current)onAway?.(result);return;}if(cancelled.current){onClose();return;}if(result.error)throw result.error;await onSaved(result.committed);onClose();return;}catch(e){if(alive.current){setError(asError(e));setPlan(undefined);}}finally{if(alive.current){setLoading(false);setRunning(false);setCommitting(false);}}}
 return <Dialog open onOpenChange={value=>{if(!value&&!committing)void close();}}><DialogContent className="settings-confirm-dialog" closeLabel={t.close} showCloseButton={!loading} aria-busy={loading}><DialogHeader><DialogTitle>{p.confirmTitle}</DialogTitle><DialogDescription>{p.confirmBody}</DialogDescription></DialogHeader>{error&&<ErrorNotice error={error} t={t}/>}{plan&&<div className="settings-plan" data-testid="settings-preview">{!plan.changed&&<p>{t.locale==="ar"?"الإعدادات مطابقة؛ لا يلزم تغيير.":"Settings already match; no changes needed."}</p>}{plan.audit?<AuditUpgradeSummary t={t} upgrade={plan.audit}/>:plan.changes.map((change,i)=><article key={i}><strong>{reasonText(change.reason_code,t.locale)}</strong><PathView path={change.path}/></article>)}<CodeNotices codes={plan.diagnostic_codes} locale={t.locale}/></div>}{loading&&<div role="status"><p>{committing?p.publishing:p.working}</p><Progress value={null} aria-label={t.progress}/></div>}<DialogFooter><Button variant="outline" data-testid="cancel-settings" disabled={committing||(loading&&!running&&!!plan)} onClick={()=>void close()}>{t.cancel}</Button>{plan?<Button data-testid="confirm-settings" disabled={loading||(!plan.changed&&!continueIfUnchanged)} onClick={()=>void apply()}>{!plan.changed&&continueIfUnchanged&&action.kind!=="save"?p.next:p.confirm}</Button>:<Button data-testid="retry-settings-preview" disabled={loading} onClick={()=>void inspect()}>{p.preview}</Button>}</DialogFooter></DialogContent></Dialog>;
}
function AuditUpgradeSummary({t,upgrade}:{t:Text;upgrade:RulesUpgrade}) {
 const p=settingsMessages[t.locale as "ar"|"en"],count=(n:number)=>skillCount(n,t.locale);
 return <div className="audit-upgrade" data-testid="audit-upgrade"><p><strong>{p.auditSummary}</strong></p><ul><li data-testid="audit-upgrade-raised">{p.auditRaised}: {count(upgrade.raised.length)}</li><li data-testid="audit-upgrade-lowered">{p.auditLowered}: {count(upgrade.lowered.length)}</li><li>{p.auditUnchanged}: {count(upgrade.unchanged)}</li><li>{p.auditOlder}: {count(upgrade.older)}</li></ul>{upgradeRows(upgrade).map(({direction,change})=><p key={`${direction}-${change.id}`} data-testid={`audit-upgrade-${direction}-row`}><bdi dir="ltr">{change.id}</bdi>{" "}<UiMark/>{" "}{labelFor(t,change.from)} <UiMark symbol={t.locale==="ar"?"←":"→"}/> {labelFor(t,change.to)}</p>)}<p className="settings-help">{p.auditUndo}</p></div>;
}
