import { UiMark, MarkedLabel } from "./UiMark";
import {visibleName} from "../lib/paths";
import {withQuery,categoryCounts,categoryOptions,toggleCategory,withCategories,emptyListState,listedItems,answeredByFacts,withFacts,STATE_FILTERS} from "../lib/vault-filter";
import {CodeNotices} from "./CodeNotices";
import {reasonText} from "../reasons";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { Search, Plus, Star, FolderOpen, RotateCcw, Package, Layers, X, Check, SlidersHorizontal, Sparkles, RefreshCw, Tags, GitBranch } from "lucide-react";
import { api, sourceApi, type OutdatedReport, asError, emptyFilter, type Catalog, type CoreError, type Skill, type Detail, type Bundle, type Groups, type ClassificationReport } from "../bridge";
import type { Text } from "../i18n";
import { Button } from "./ui/button";
import { Input } from "./ui/input";
import { Checkbox } from "./ui/checkbox";
import { Popover } from "radix-ui";
import { AuditIndicator } from "./AuditIndicator";
import { ClassifyDialog, type ClassifySelection } from "./ClassifyDialog";
import { skillCount } from "../lib/presentation";
import { detailPane, retriesDetail } from "../lib/skill-panel";
import { afterClassification } from "../lib/classification";
import { forVault, heldFor, type ForVault, type HeldFor } from "../lib/vault-scope";
import type { UndoOfferEvent } from "../lib/undo-offer";
import { Badge } from "./ui/badge";
import { Skeleton } from "./ui/skeleton";
import { Tabs, TabsList, TabsTrigger, TabsContent } from "./ui/tabs";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogDescription, DialogFooter } from "./ui/dialog";
import { ErrorNotice, EmptyNotice, Choice, labelFor, categoryLabel } from "./common";
import { SkillDetails, safeMarkdown } from "./SkillDetails";
import { ImportDialog } from "./ImportDialog";
import { BundleEditor } from "./BundleEditor";
import {SourceUpdateDialog} from "./SourceUpdateDialog";
import {BatchReviewDialog} from "./BatchReviewDialog";
import {OverlapPairs} from "./OverlapPairs";
import type {OverlapPair} from "../lib/overlap-pairs";
import {sourceMessages} from "../source-i18n";
import {importMessages} from "../import-i18n";
import type {ImportMode} from "../lib/import-flow";
export function VaultScreen({t,initialUndo=false,onUndoOffer}:{t:Text;initialUndo?:boolean;onUndoOffer?:(event:UndoOfferEvent)=>void}) {
 const sourceText=sourceMessages[t.locale as "ar"|"en"],importText=importMessages[t.locale as "ar"|"en"];
 const [sourceReport,setSourceReport]=useState<OutdatedReport|null>(null),[checkedAt,setCheckedAt]=useState<Date|null>(null),[checkingSources,setCheckingSources]=useState(false),[updatingSource,setUpdatingSource]=useState<string|null>(null);
 const sourceId=useRef(""),sourceCancelled=useRef(false),sourceMounted=useRef(true);
 useEffect(()=>{sourceMounted.current=true;return()=>{sourceMounted.current=false;};},[]);
 async function checkSources(){setCheckingSources(true);setError(undefined);sourceCancelled.current=false;const job=crypto.randomUUID();sourceId.current=job;try{await sourceApi.start(job,{action:"check"});while(sourceMounted.current && !sourceCancelled.current){const status=await sourceApi.status(job);if(status.done){if(!sourceMounted.current || sourceCancelled.current)return;if(status.error)throw status.error;setSourceReport(status.report as OutdatedReport);setCheckedAt(new Date());return;}await new Promise(resolve=>setTimeout(resolve,100));}}catch(e){if(sourceMounted.current&&!sourceCancelled.current)setError(asError(e));}finally{try{await sourceApi.cancel(job);}catch(e){if(sourceMounted.current)setError(asError(e));}if(sourceMounted.current)setCheckingSources(false);}}
 async function cancelSourceCheck(){sourceCancelled.current=true;try{await sourceApi.cancel(sourceId.current);}catch(e){setError(asError(e));}}
 const [filter,setFilter]=useState(emptyFilter);const [query,setQuery]=useState("");const [composing,setComposing]=useState(false);
 const [catalog,setCatalog]=useState<Catalog>();const [catalogFor,setCatalogFor]=useState<typeof filter>();const [categories,setCategories]=useState<string[]>([]);const [categoryTotals,setCategoryTotals]=useState<Map<string,number>>(()=>new Map());const [error,setError]=useState<CoreError>();
 const [loading,setLoading]=useState(true);const [ahead,setAhead]=useState(false);const [busy,setBusy]=useState(false);const [revision,setRevision]=useState(0);const [selected,setSelected]=useState<string|null>(null);const [detail,setDetail]=useState<Detail>();const [detailFailure,setDetailFailure]=useState<{id:string;error:CoreError}|null>(null);const [detailTry,setDetailTry]=useState(0);
 const [tab,setTab]=useState("skills");const [heldBundles,setBundles]=useState<ForVault<Bundle>>();const [heldGroups,setGroups]=useState<HeldFor<Groups>>();const [pairSkips,setPairSkips]=useState<{skill_ids:string[]}[]>([]);const [allSkills,setAllSkills]=useState<Skill[]>([]);const [pairsRevision,setPairsRevision]=useState(0);
 const [add,setAdd]=useState<string|null>(null);const [addMode,setAddMode]=useState<ImportMode>("add");const [follow,setFollow]=useState<string|null>(null);const [editor,setEditor]=useState<Bundle|null|undefined>(undefined);const [drag,setDrag]=useState(false);
 const [classifying,setClassifying]=useState<ClassifySelection|null>(null);
 const [pendingCount,setPendingCount]=useState(0);const [vaultCount,setVaultCount]=useState(0);const [batchReview,setBatchReview]=useState(false);
 const [notice,setNotice]=useState<"saved"|"undoDone"|undefined>(initialUndo?"saved":undefined);const [canUndo,setCanUndo]=useState(initialUndo);const [undoConfirm,setUndoConfirm]=useState(false);
 useEffect(()=>{if(composing)return;const timer=setTimeout(()=>setFilter(f=>withQuery(f,query)),180);return()=>clearTimeout(timer);},[query,composing]);
 // Favorites, audit and state show their rows at once from the last list of every skill,
 // ahead of the core's own answer, which replaces them. An edit, a new vault or a failed
 // read ends that head start.
 const every=useRef<{catalog:Catalog;revision:number}>(undefined);
 const keepEvery=(catalog:Catalog,revision:number)=>{if(catalog.items.length===catalog.total)every.current={catalog,revision};};
 useEffect(()=>{
  let active=true;const held=every.current?.revision===revision&&answeredByFacts(filter)?every.current.catalog:undefined;
  const show=(data:Catalog)=>{setCatalog(data);setCatalogFor(filter);setSelected(id=>data.items.some(i=>i.skill.id===id)?id:null);};
  setLoading(true);setAhead(!!held);setError(undefined);if(held)show({...held,items:withFacts(held.items,filter)});
  void api.catalog(filter).then(data=>{if(active){keepEvery(data,revision);show(data);}}).catch(e=>{if(active){if(held){every.current=undefined;setCatalogFor(undefined);}setError(asError(e));}}).finally(()=>{if(active)setLoading(false);});
  return()=>{active=false;};
 },[filter,revision]);
 useEffect(()=>{let active=true;void api.catalog(emptyFilter).then(data=>{if(active){keepEvery(data,revision);setPendingCount(data.items.filter(i=>i.classified_by==="pending").length);setVaultCount(data.total);setCategoryTotals(categoryCounts(data.items));setAllSkills(data.items.map(i=>i.skill));}}).catch(()=>{if(active){setPendingCount(0);setVaultCount(0);setCategoryTotals(new Map());setAllSkills([]);}});return()=>{active=false;};},[revision]);
 useEffect(()=>{setDetailFailure(null);if(!selected){setDetail(undefined);return;}let active=true;setDetail(undefined);void api.detail(selected).then(d=>{if(active)setDetail(d);}).catch(e=>{if(active)setDetailFailure({id:selected,error:asError(e)});});return()=>{active=false;};},[selected,revision,detailTry]);
 // The preview code loads while the detail is read, not after it. A failure is shown where the preview would be.
 useEffect(()=>{if(selected)void safeMarkdown.load().catch(()=>undefined);},[selected]);
 const vault=catalog?.vault;
 useEffect(()=>{let active=true;if(tab==="bundles"&&vault!==undefined)void api.bundles().then(d=>{if(active)setBundles({vault,items:d});}).catch(e=>{if(active)setError(asError(e));});if(tab==="groups"&&vault!==undefined)void api.groups().then(d=>{if(active)setGroups({vault,value:d});}).catch(e=>{if(active)setError(asError(e));});return()=>{active=false;};},[tab,revision,vault]);
 const bundles=forVault(heldBundles,vault);
 const groups=heldFor(heldGroups,vault);
 // V2: skipped pairs live in local state, outside the vault; reloading them does not touch the catalog.
 useEffect(()=>{let active=true;if(tab==="groups")void api.pairSkips().then(d=>{if(active)setPairSkips(d);}).catch(e=>{if(active){setPairSkips([]);setError(asError(e));}});return()=>{active=false;};},[tab,revision,pairsRevision]);
 useEffect(()=>{let remove:(()=>void)|undefined;let active=true;void getCurrentWebviewWindow().onDragDropEvent(event=>{if(!active)return;if(event.payload.type==="enter")setDrag(true);else if(event.payload.type==="leave")setDrag(false);else if(event.payload.type==="drop"){setDrag(false);if(event.payload.paths.length===1){setAddMode("add");setAdd(event.payload.paths[0]);}else setError({code:"ONE_SOURCE_REQUIRED",message:t.inputSource});}}).then(fn=>{if(active)remove=fn;else fn();}).catch(e=>setError(asError(e)));return()=>{active=false;remove?.();};},[t]);
 // V1: the chosen categories narrow what the core returned, as a union.
 const listed=catalog?listedItems(catalog.items,catalogFor,filter,loading):undefined;
 const visible=useMemo(()=>listed?withCategories(listed,categories):[],[listed,categories]);
 useEffect(()=>{if(catalog&&selected&&!visible.some(i=>i.skill.id===selected))setSelected(null);},[catalog,selected,visible]);
 // 0.11 item 5: «تابع التحديثات» opens the installed skill once the list shows it; its details hold the source and «مراجعة تحديث المصدر».
 useEffect(()=>{if(follow&&visible.some(i=>i.skill.id===follow)){setSelected(follow);setFollow(null);}},[follow,visible]);
 const clearFilters=()=>{setQuery("");setFilter(emptyFilter);setCategories([]);};
 const refresh=useCallback(()=>{setCanUndo(true);setNotice("saved");setRevision(r=>r+1);},[]);
 // r6: the automatic approval can be the run's only commit.
 // N1: kept in a ref so the dialog's onSaved stays stable while a run polls.
 const undoOffer=useRef(onUndoOffer);undoOffer.current=onUndoOffer;
 const classificationSaved=useCallback((report:ClassificationReport,approvalUndone?:boolean)=>{const next=afterClassification(report,approvalUndone);if(next==="refresh")refresh();else if(next==="undone"){setCanUndo(false);setNotice("undoDone");undoOffer.current?.("undone");setRevision(r=>r+1);}else if(next==="reload")setRevision(r=>r+1);},[refresh]);
 async function mutate(action:()=>Promise<unknown>){setBusy(true);setError(undefined);try{const result=await action();if(result&&typeof result==="object"&&"committed" in result&&result.committed===false)return;refresh();}catch(e){setError(asError(e));}finally{setBusy(false);}}
 async function chooseVault(){try{const path=await open({directory:true,multiple:false});if(typeof path==="string"){const data=await api.connect(path);sourceCancelled.current=true;setEditor(undefined);setCatalog(data);setCatalogFor(emptyFilter);setPendingCount(data.items.filter(i=>i.classified_by==="pending").length);setVaultCount(data.total);setCategoryTotals(categoryCounts(data.items));setCategories([]);setSourceReport(null);setCheckedAt(null);setSelected(null);setFollow(null);setFilter(emptyFilter);setQuery("");setCanUndo(false);setNotice(undefined);onUndoOffer?.("vault-chosen");setRevision(r=>r+1);}}catch(e){setError(asError(e));}}
 async function pairDecision(action:()=>Promise<void>){setBusy(true);setError(undefined);try{await action();setPairsRevision(r=>r+1);}catch(e){setError(asError(e));}finally{setBusy(false);}}
 const alternatives=(pair:OverlapPair)=>setEditor({name:"",title:"",agents:["claude","codex"],skills:pair.ids.map((id,i)=>({id,role:i===0?"primary":"secondary",group:"function"}))});
 async function undo(){setUndoConfirm(false);setBusy(true);try{await api.undo();setCanUndo(false);setNotice("undoDone");onUndoOffer?.("undone");setRevision(r=>r+1);}catch(e){onUndoOffer?.("undo-failed");setError(asError(e));}finally{setBusy(false);}}
 const chips:{key:string;label:string;remove:()=>void;category?:string}[]=categories.map(name=>({key:`category:${name}`,category:name,label:`${t.category}: ${categoryLabel(t,name)}`,remove:()=>setCategories(c=>toggleCategory(c,name))}));
 chips.push(...(["agent","audit","state"] as const).flatMap(key=>filter[key]?[{key,label:`${t[key]}: ${labelFor(t,filter[key]!)}`,remove:()=>setFilter(f=>({...f,[key]:null}))}]:[]));
 if(filter.pinned)chips.push({key:"pinned",label:t.favorites,remove:()=>setFilter(f=>({...f,pinned:false}))});
 const followSkill=(id:string)=>{setAdd(null);setTab("skills");if(chips.length||query)clearFilters();setFollow(id);};
 const number=(n:number)=>new Intl.NumberFormat(t.locale).format(n);
 const pane=detailPane(selected,detail,detailFailure?.id??null);
 const empty=catalog&&listed===catalog.items&&!visible.length?emptyListState(catalog.total,filter,query,categories):undefined;
 const options=(all:string,values:string[])=>[{value:"all",label:all},...values.map(value=>({value,label:labelFor(t,value)}))];
 return <div className="vault-screen">
  {drag&&<div className="drop-overlay">{t.dropReady}</div>}
  <div className="vault-toolbar">
   <div className="search-box"><Search aria-hidden="true"/><Input aria-label={t.search} data-testid="search" placeholder={t.searchHint} value={query} onCompositionStart={()=>setComposing(true)} onCompositionEnd={e=>{setComposing(false);setQuery(e.currentTarget.value);}} onChange={e=>setQuery(e.target.value)} dir="auto"/>{query&&<Button size="icon-sm" variant="ghost" aria-label={t.clear} onClick={()=>{setQuery("");setFilter(f=>({...f,query:""}));}}><X/></Button>}</div>
   <Button variant={filter.pinned?"secondary":"outline"} className="favorites-button" aria-pressed={filter.pinned} aria-label={t.favorites} data-testid="filter-pinned" onClick={()=>setFilter({...filter,pinned:!filter.pinned})}><Star className={filter.pinned?"starred":""}/><span>{t.favorites}</span></Button>
   <Popover.Root><Popover.Trigger asChild><Button variant={categories.length?"secondary":"outline"} className="categories-button" data-testid="categories-entry" data-selected-count={categories.length} disabled={!catalog}><Tags/><span className="categories-label">{t.categories}</span>{categories.length>0&&<span className="tab-count">{number(categories.length)}</span>}</Button></Popover.Trigger><Popover.Portal><Popover.Content className="filter-panel category-panel" sideOffset={8} align="end" aria-label={t.categories} data-testid="category-panel">
    {catalog&&categoryOptions(catalog.categories,categoryTotals).map(({name,count})=>{const checked=categories.includes(name);return <label key={name} className="category-option" data-testid={`category-option-${name}`} data-category={name} data-count={count} data-checked={checked}><Checkbox checked={checked} onCheckedChange={()=>setCategories(c=>toggleCategory(c,name))}/><span dir="auto" className="category-name" title={name}>{categoryLabel(t,name)}</span><span className="category-count" title={skillCount(count,t.locale)}>{number(count)}</span></label>;})}
    {catalog&&!catalog.categories.length&&!categoryTotals.size&&<p className="notice">{t.noCategories}</p>}
   </Popover.Content></Popover.Portal></Popover.Root>
   <Popover.Root><Popover.Trigger asChild><Button variant="outline" data-testid="toggle-filters"><SlidersHorizontal/>{t.filter}</Button></Popover.Trigger><Popover.Portal><Popover.Content className="filter-panel" sideOffset={8} align="end" aria-label={t.filter}>
    {(["agent","audit","state"] as const).map(key=><div key={key}><span>{t[key]}</span><Choice testId={`filter-${key}`} label={t[key]} value={filter[key]||"all"} options={key==="agent"?options(t.allAgents,["claude","codex","cursor"]):key==="audit"?options(t.allAudits,["clean","review","risky","unscanned"]):options(t.allStates,STATE_FILTERS)} onChange={value=>setFilter(f=>({...f,[key]:value==="all"?null:value}))}/></div>)}
   </Popover.Content></Popover.Portal></Popover.Root>
   <Button variant="outline" aria-label={t.chooseVault} title={catalog?.vault||t.chooseVault} data-testid="choose-vault" onClick={()=>void chooseVault()} disabled={busy}><FolderOpen/></Button>
   <Button variant="outline" data-testid="check-source-updates" className="check-source-button" title={sourceText.check} aria-label={sourceText.check} disabled={busy||checkingSources||!catalog} onClick={()=>void checkSources()}><RefreshCw/><span>{sourceText.check}</span></Button>
   <Button data-testid="add-skill" onClick={()=>{setAddMode("add");setAdd("");}} disabled={busy||!catalog} variant="outline"><Plus data-icon="inline-start"/>{t.add}</Button>
   <Button data-testid="install-github" className="install-github-button" title={importText.installGithub} aria-label={importText.installGithub} onClick={()=>{setAddMode("github");setAdd("");}} disabled={busy||!catalog} variant="outline"><GitBranch data-icon="inline-start"/><span>{importText.installGithub}</span></Button>
  </div>
  {checkingSources&&<div className="source-check-status" role="status"><span>{sourceText.checking}</span><Button size="sm" variant="ghost" data-testid="cancel-source-check" onClick={()=>void cancelSourceCheck()}>{t.cancel}</Button></div>}
  {sourceReport&&checkedAt&&<details className="source-check-results" data-testid="source-check-results" data-checked-at={checkedAt.getTime()}><summary>{sourceText.lastCheck}: {checkedAt.toLocaleTimeString(t.locale)}{!sourceReport.complete&&<>{" "}<UiMark/>{" "}{sourceText.partial}</>}</summary><ul>{sourceReport.items.map(item=><li key={item.id}><bdi>{item.id}</bdi>{" "}<UiMark/>{" "}{reasonText(item.reason_code,t.locale)}</li>)}</ul></details>}
  {error&&<div className="screen-notice"><ErrorNotice t={t} error={error}/></div>}
  {notice&&<div className="save-notice" role="status"><span><Check/>{t[notice]}</span>{canUndo&&<Button size="sm" variant="ghost" data-testid="undo" disabled={busy} onClick={()=>setUndoConfirm(true)}><RotateCcw data-icon="inline-start"/>{t.undo}</Button>}</div>}
  {!catalog ? loading?<div className="loading-list" aria-label={t.loading}><Skeleton className="h-16"/><Skeleton className="h-16"/><Skeleton className="h-16"/></div>:<EmptyNotice title={t.noVault} body={t.noVaultBody}><Button variant="outline" onClick={()=>void chooseVault()}>{t.chooseVault}</Button></EmptyNotice> : <>
  <Tabs value={tab} onValueChange={setTab} className="vault-tabs"><div className="vault-tabs-header"><TabsList variant="line"><TabsTrigger value="skills" data-testid="vault-tab-skills">{t.skills}<span className="tab-count" title={skillCount(catalog.total,t.locale)}>{new Intl.NumberFormat(t.locale).format(catalog.total)}</span></TabsTrigger><TabsTrigger value="bundles" data-testid="vault-tab-bundles"><Package/>{t.bundles}</TabsTrigger><TabsTrigger value="groups" data-testid="vault-tab-groups"><Layers/>{t.groups}</TabsTrigger></TabsList></div>
  <TabsContent value="skills" className="skills-tab">
   <div className="results-toolbar"><div className="filter-chips">{chips.map(chip=><Button key={chip.key} variant="secondary" size="sm" className="filter-chip" data-filter={chip.category!==undefined?"category":chip.key} data-category={chip.category} aria-label={`${t.removeFilter}: ${chip.label}`} onClick={chip.remove}>{chip.label}<X/></Button>)}</div>{listed===catalog.items&&<span data-testid="result-count" data-count={visible.length}>{visible.length===catalog.total?skillCount(catalog.total,t.locale):`${skillCount(visible.length,t.locale)} ${t.total} ${skillCount(catalog.total,t.locale)}`}</span>}{pendingCount>0?<Button size="sm" variant="outline" data-testid="vault-classify-pending" disabled={busy||loading} onClick={()=>setClassifying({pending:true})}>{t.classifyPending} ({new Intl.NumberFormat(t.locale).format(pendingCount)})</Button>:vaultCount>0&&<span className="all-classified" role="status" data-testid="vault-all-classified"><MarkedLabel text={t.allClassified}/></span>}{catalog.items.some(item=>item.state==="proposal")&&<Button size="sm" variant="outline" data-testid="open-batch-review" disabled={busy||loading} onClick={()=>setBatchReview(true)}><Check data-icon="inline-start"/>{t.locale==="ar"?"مراجعة الأوصاف المقترحة":"Review proposed descriptions"}</Button>}{(chips.length>0||query)&&<Button size="sm" variant="ghost" data-testid="clear-filters" onClick={clearFilters}>{t.clear}</Button>}</div>
   <CodeNotices codes={catalog.diagnostic_codes} locale={t.locale}/>
   <div className="catalog-layout"><section className="skill-list" aria-label={t.skills} aria-busy={loading||(!composing&&query!==filter.query)}>{loading&&!ahead&&<div className="list-loading" role="status">{t.loading}</div>}{visible.length?visible.map(({skill,state,classified_by,auto_approved_unreviewed})=><article className="skill-row" key={skill.id} data-selected={selected===skill.id} data-testid={`skill-${skill.id}`}><button type="button" className="skill-select" disabled={loading&&!ahead} onClick={()=>{if(retriesDetail(selected,skill.id,detailFailure?.id??null))setDetailTry(n=>n+1);setSelected(skill.id);}} aria-pressed={selected===skill.id}><div className="row-top"><strong dir="auto" title={visibleName(skill.name)}>{visibleName(skill.name)}</strong><AuditIndicator level={skill.audit_level} t={t}/></div><p className="row-description" dir="auto">{skill.description}</p></button><div className="row-meta">{sourceReport?.items.find(item=>item.id===skill.id)?.status==="outdated"&&<Badge variant="secondary" data-testid={`source-update-${skill.id}`}>{sourceText.available}</Badge>}<Badge variant="outline" title={skill.category}>{categoryLabel(t,skill.category)}</Badge>{classified_by==="keywords"?<><Badge variant="secondary" className="approximate-badge" data-testid={`approximate-${skill.id}`}>{t.approximate}</Badge><Button size="sm" variant="ghost" className="classify-row-button" data-testid={`classify-${skill.id}`} disabled={busy||loading} onClick={()=>setClassifying({id:skill.id})}><Sparkles/>{t.classifyAgent}</Button></>:<span className={state==="proposal"?"pending-label":""}>{labelFor(t,state)}</span>}{auto_approved_unreviewed&&<Badge variant="secondary" className="auto-unreviewed-badge" data-testid={`auto-unreviewed-${skill.id}`}>{t.auto_unreviewed}</Badge>}</div><Button variant="ghost" size="icon-sm" className="row-pin" aria-label={`${skill.pinned?t.unpin:t.pin}: ${visibleName(skill.name)}`} data-testid={`pin-${skill.id}`} disabled={busy||loading} onClick={()=>void mutate(()=>api.pin(skill.id,!skill.pinned))}><Star className={skill.pinned?"starred":""}/></Button></article>):listed!==catalog.items?null:empty?.kind==="no-results"?<EmptyNotice testId="vault-empty-filtered" title={t.noResults} body={empty.categories.length?undefined:t.noResultsBody}>{empty.categories.length>0&&<p className="empty-categories" data-testid="empty-categories" data-categories={empty.categories.join(",")}>{t.chosenCategories}: {empty.categories.map((name,i)=><span key={name}>{i>0&&(t.locale==="ar"?"، ":", ")}<bdi>{categoryLabel(t,name)}</bdi></span>)}</p>}{empty.clearable&&<Button variant="outline" size="sm" data-testid="empty-clear-filters" onClick={clearFilters}>{t.removeFilters}</Button>}</EmptyNotice>:<EmptyNotice title={t.emptyVault} body={t.emptyVaultBody}/>}</section>
    {pane==="error"&&detailFailure?<section className="empty-detail" data-testid="detail-error"><ErrorNotice t={t} error={detailFailure.error}/></section>:selected ? detail?<SkillDetails t={t} data={detail} categories={catalog.categories} busy={busy} onChange={mutate} onClose={()=>setSelected(null)} onClassify={id=>setClassifying({id})} onUpdate={setUpdatingSource} sourceUpdateAvailable={sourceReport?.items.find(item=>item.id===selected)?.status==="outdated"}/>:<div className="detail-loading" role="status"><Skeleton className="h-10"/><Skeleton className="h-40"/></div>:<section className="empty-detail"><EmptyNotice title={t.selectSkill} body={t.selectBody}/></section>}
   </div>
  </TabsContent>
  <TabsContent value="bundles" className="bundles-tab"><div className="section-toolbar"><Button data-testid="new-bundle" variant="outline" onClick={()=>setEditor(null)}><Plus data-icon="inline-start"/>{t.newBundle}</Button></div>{bundles.length?<div className="bundle-list">{bundles.map(bundle=><article className="bundle-card" key={bundle.name}><div><h2 dir="auto">{bundle.title}</h2><code>{bundle.name}</code></div><p>{skillCount(bundle.skills.length,t.locale)}{" "}<UiMark/>{" "}<bdi>{bundle.agents.join(" / ")}</bdi></p><ul>{bundle.skills.map(s=><li key={s.id}><bdi>{s.id}</bdi><span>{labelFor(t,s.role)}{s.group&&<>{" "}<UiMark/>{" "}{s.group}</>}</span></li>)}</ul><Button size="sm" variant="outline" onClick={()=>setEditor(bundle)}>{t.editBundle}</Button></article>)}</div>:<EmptyNotice title={t.noBundles}/>}</TabsContent>
  <TabsContent value="groups" className="groups-tab"><p className="notice">{t.groupHint}</p><CodeNotices codes={groups?.diagnostic_codes} locale={t.locale}/><OverlapPairs t={t} groups={groups} skills={allSkills} skipped={pairSkips} busy={busy} onAlternatives={alternatives} onSkip={pair=>void pairDecision(()=>api.skipPair(pair.ids))} onRestore={pair=>void pairDecision(()=>api.restorePair(pair.ids))}/></TabsContent>
  </Tabs>
  </>}
  {updatingSource!==null&&<SourceUpdateDialog id={updatingSource} t={t} onClose={()=>setUpdatingSource(null)} onSaved={()=>{setSourceReport(null);setCheckedAt(null);refresh();}}/>}
  {batchReview&&<BatchReviewDialog t={t} onClose={()=>setBatchReview(false)} onSaved={refresh}/>}
  {classifying!==null&&<ClassifyDialog {...classifying} t={t} onClose={()=>setClassifying(null)} onSaved={classificationSaved}/>}
  {add!==null&&<ImportDialog t={t} initial={add} mode={addMode} onClose={()=>setAdd(null)} onSaved={refresh} onFollow={followSkill}/>}
  {editor!==undefined&&catalog&&<BundleEditor key={catalog.vault} t={t} initial={editor} vault={catalog.vault} onClose={()=>setEditor(undefined)} onSaved={refresh}/>}
  <Dialog open={undoConfirm} onOpenChange={setUndoConfirm}><DialogContent closeLabel={t.close}><DialogHeader><DialogTitle>{t.confirmUndo}</DialogTitle><DialogDescription>{t.confirmUndoBody}</DialogDescription></DialogHeader><DialogFooter><Button variant="outline" onClick={()=>setUndoConfirm(false)}>{t.cancel}</Button><Button data-testid="confirm-undo" onClick={()=>void undo()}>{t.undo}</Button></DialogFooter></DialogContent></Dialog>
 </div>;
}
