import { UiMark } from "./UiMark";
import {visibleName} from "../lib/paths";
import {AuditDetails} from "./AuditDetails";
import {PathView} from "./PathView";
import {CodeNotices} from "./CodeNotices";
import {reasonText} from "../reasons";
import { useEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { FolderOpen, FileArchive, RefreshCw } from "lucide-react";
import { api, settingsApi, asError, type CoreError, type ImportReport } from "../bridge";
import { mainAction, importSession, installResult, installedView, autoApproveFrom, dialogStart, lfsNotes, lfsText, type ImportMode, type InstallResult } from "../lib/import-flow";
import { importMessages } from "../import-i18n";
import type { Text } from "../i18n";
import { Button } from "./ui/button";
import { Input } from "./ui/input";
import { Checkbox } from "./ui/checkbox";
import { Progress } from "./ui/progress";
import { Field, FieldGroup, FieldLabel } from "./ui/field";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogDescription, DialogFooter } from "./ui/dialog";
import { ErrorNotice, labelFor } from "./common";

// 0.11 item 5: the vault's real `auto_approve_descriptions` (off by default), or undefined when it cannot be read.
async function autoApproval(){try{return autoApproveFrom(await settingsApi.read());}catch{return undefined;}}
export function ImportDialog({t,initial,mode="add",onClose,onSaved,onFollow}:{t:Text;initial:string;mode?:ImportMode;onClose:()=>void;onSaved:()=>void;onFollow?:(id:string)=>void}) {
  const it=importMessages[t.locale as "ar"|"en"];const field=useRef<HTMLInputElement>(null);const [installed,setInstalled]=useState<InstallResult>();
  // 0.11 item 4: the GitHub mode starts with an empty field that takes the focus.
  const [start]=useState(()=>dialogStart(mode,initial));const [input,setInput]=useState(start.input);const [report,setReport]=useState<ImportReport>();const [error,setError]=useState<CoreError>();
  const [busy,setBusy]=useState(false);const [poll,setPoll]=useState(false);const [stage,setStage]=useState("preparing");
  const [prepared,setPrepared]=useState(false);const [committing,setCommitting]=useState(false);const [selected,setSelected]=useState<string[]>([]);
  const [risky,setRisky]=useState(false);const [suffix,setSuffix]=useState("");const [session]=useState(()=>importSession(api));
  function show(value:ImportReport){setRisky(false);setReport(value);setSelected(value.items.filter(i=>i.selected).map(i=>i.path));}
  async function inspect(){setBusy(true);setError(undefined);try{await api.cancelImport();show(await api.previewImport(input));setPrepared(false);}catch(e){setError(asError(e));}finally{setBusy(false);}}
  // 0.11 item 4: «معاينة» checks the input without the network, then starts the step that downloads.
  // Item 1 (review xr1 X1): a cancel during either step starts nothing after it.
  async function preview(){setBusy(true);setError(undefined);try{if(await session.preview(input)){setStage("preparing");setPoll(true);}else setBusy(false);}catch(e){setError(asError(e));setBusy(false);}}
  async function prepare(){setBusy(true);setError(undefined);try{if(await session.prepare(input)){setStage("preparing");setPoll(true);}else setBusy(false);}catch(e){setError(asError(e));setBusy(false);}}
  async function cancel(close=true){try{if(await session.cancel()){setPoll(false);setBusy(false);setPrepared(false);setCommitting(false);if(close)onClose();}}catch(e){setError(asError(e));}}
  useEffect(()=>{if(!poll)return;let active=true;let timer:ReturnType<typeof setTimeout>;
    async function tick(){try{const status=await api.importStatus();if(!active)return;setStage(status.stage);if(status.done){setPoll(false);setBusy(false);if(status.error){setError(status.error);setPrepared(status.prepared);setCommitting(false);if(status.error.code==="IMPORT_PREVIEW_CHANGED"){setRisky(false);setPrepared(false);setReport(undefined);await api.cancelImport();}else if(!status.prepared)await api.cancelImport();}else if(status.report){if(committing){await api.cancelImport();if(status.report.committed){onSaved();const result=installResult(status.report,await autoApproval());if(result){setCommitting(false);setPrepared(false);setReport(undefined);setInstalled(result);return;}}onClose();}else{show(status.report);setPrepared(true);}}}else timer=setTimeout(tick,150);}catch(e){if(active){setError(asError(e));setPoll(false);setBusy(false);}}}
    void tick();return()=>{active=false;clearTimeout(timer);};
  },[poll,committing]);
  async function commit(){if(!report)return;setBusy(true);setError(undefined);try{await api.commitImport(report,selected,risky,suffix||null);setCommitting(true);setStage("staging");setPoll(true);}catch(e){setError(asError(e));setBusy(false);}}
  async function pick(directory:boolean){try{const path=await open({directory,multiple:false,...(!directory?{filters:[{name:"ZIP",extensions:["zip"]}]}:{})});if(typeof path==="string"){setInput(path);setReport(undefined);}}catch(e){setError(asError(e));}}
  const action=mainAction(mode,report,prepared);
  // 0.11 item 6 (review xr1 X4): which skill has Git LFS pointer files, shown in its own card.
  const lfs=new Map(lfsNotes(report).map(note=>[note.path,note]));
  const view=installed&&installedView(installed,t,it,!!onFollow);
  return <Dialog open onOpenChange={value=>{if(!value)void cancel();}}><DialogContent className="import-dialog" data-mode={mode} closeLabel={t.close} showCloseButton={!busy} onOpenAutoFocus={start.focusField?e=>{e.preventDefault();field.current?.focus();}:undefined}><DialogHeader><DialogTitle>{view?view.title:t.importTitle}</DialogTitle><DialogDescription>{t.selectionNote}</DialogDescription></DialogHeader>
    {installed&&view?<>
    <div className="import-result" role="status" data-testid="import-result" data-description={installed.description}><p>{view.intro}</p>
     <ul className="import-items">{view.skills.map(skill=><li className="import-item" key={skill.id} data-testid={`import-installed-${skill.id}`}><strong dir="auto">{skill.name}</strong><span className="pending-label">{skill.state}</span>{skill.follow&&onFollow&&<Button size="sm" variant="outline" data-testid={`import-follow-${skill.id}`} onClick={()=>onFollow(skill.id)}><RefreshCw data-icon="inline-start"/>{skill.follow}</Button>}{skill.pinned&&<span className="import-pinned" data-testid={`import-pinned-${skill.id}`}>{skill.pinned}</span>}</li>)}</ul>
     <p className="notice" data-testid="import-description-note">{view.description}</p>
     {view.followNote&&<p className="notice">{view.followNote}</p>}</div>
    <DialogFooter><Button data-testid="import-done" onClick={onClose}>{view.done}</Button></DialogFooter>
    </>:<>
    {error&&<ErrorNotice error={error} t={t}/>}
    <FieldGroup><Field><FieldLabel htmlFor="import-source">{t.inputSource}</FieldLabel><Input ref={field} id="import-source" data-testid="import-source" value={input} placeholder={mode==="github"?it.githubPlaceholder:undefined} disabled={busy||prepared} onChange={e=>{setInput(e.target.value);setReport(undefined);}} dir="auto"/><div className="button-row"><Button variant="outline" size="sm" disabled={busy||prepared} onClick={()=>void pick(true)}><FolderOpen data-icon="inline-start"/>{t.chooseFolder}</Button><Button variant="outline" size="sm" disabled={busy||prepared} onClick={()=>void pick(false)}><FileArchive data-icon="inline-start"/>{t.chooseZip}</Button></div></Field></FieldGroup>
    {mode==="github"&&!report&&!prepared&&<p className="notice" data-testid="import-github-note">{it.githubNote}</p>}
    {busy&&<div role="status" className="operation-progress"><p>{labelFor(t,stage)}</p><Progress aria-label={t.progress} value={null}/></div>}
    {report?.requires_preparation&&<p className="notice">{t.prepareNote}</p>}
    {report&&!report.requires_preparation&&<><p className="minor-label">{t.selectImport}</p><div className="import-items">{report.items.map(item=><div className="import-item" key={item.path}><label><Checkbox aria-label={visibleName(item.name||item.path)} checked={selected.includes(item.path)} disabled={busy||item.status==="broken"} onCheckedChange={checked=>{setRisky(false);setSelected(checked?[...selected,item.path]:selected.filter(id=>id!==item.path));}}/><strong dir="auto">{visibleName(item.name||item.path)}</strong>{item.id&&item.id!==item.name&&<code>{visibleName(item.id)}</code>}<span>{labelFor(t,item.status)}</span></label><p><PathView path={item.path}/></p><p>{labelFor(t,item.audit.level)}{item.error&&<>{" "}<UiMark/>{" "}{reasonText(item.reason_code||"IMPORT_ITEM_INVALID",t.locale)}</>}</p>{lfs.has(item.path)&&<p className="notice" data-testid="import-lfs">{lfsText(it,lfs.get(item.path)!)}</p>}<AuditDetails audit={item.audit} t={t}/></div>)}</div>
      <Field><FieldLabel htmlFor="import-suffix">{t.suffix}</FieldLabel><Input id="import-suffix" value={suffix} onChange={e=>setSuffix(e.target.value)} disabled={busy} dir="ltr"/></Field>
      <label className="checkbox-label"><Checkbox checked={risky} disabled={busy} onCheckedChange={v=>setRisky(v===true)}/>{t.allowRisky}</label>
    </>}
    <CodeNotices codes={report?.diagnostic_codes} locale={t.locale}/>
    <DialogFooter><Button variant="outline" disabled={busy&&stage==="committing"} onClick={()=>void cancel()}>{t.cancel}</Button>{action!=="confirm" ? <Button disabled={busy||!input.trim()} data-testid="import-inspect" data-action={action} onClick={()=>void(action==="preview"?preview():action==="prepare"?prepare():inspect())}>{action==="preview"?it.preview:action==="prepare"?t.prepare:t.inspect}</Button>:<Button disabled={busy||selected.length===0} data-testid="import-confirm" onClick={()=>void commit()}>{t.importConfirm}</Button>}</DialogFooter>
    </>}
  </DialogContent></Dialog>;
}
