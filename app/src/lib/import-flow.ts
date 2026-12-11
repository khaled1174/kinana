import type {ImportReport} from "../bridge";
import type {ImportText} from "../import-i18n";
import {visibleName} from "./paths.ts";
import {labelFor} from "./presentation.ts";

// 0.11 items 4 and 5 (owner, 2026-12-09). The add dialog opened from the
// vault's «ثبّت من رابط GitHub» button: the field starts empty and focused,
// and nothing is fetched before the user presses «معاينة».
export type ImportMode="add"|"github";
export type MainAction="inspect"|"prepare"|"preview"|"confirm";

/** What the dialog starts with. The GitHub mode always starts with an empty
 * field that takes the focus, ready to paste; the add mode keeps the path it
 * was opened with (a dropped folder) and the dialog's usual focus. Starting
 * calls nothing. */
export function dialogStart(mode:ImportMode,initial:string):{input:string;focusField:boolean}{
 return mode==="github"?{input:"",focusField:true}:{input:initial,focusField:false};
}

/** The dialog's main button. In the add mode the two existing steps stay two
 * buttons: «عرض المعاينة» checks the input without the network, then
 * «تحضير المصدر ومعاينته» downloads or extracts it. In the GitHub mode one
 * button, «معاينة», runs both (reading of the implementer, waiting for the
 * owner). Once a source is prepared the button confirms the import. */
export function mainAction(mode:ImportMode,report:ImportReport|undefined,prepared:boolean):MainAction{
 if(prepared)return "confirm";
 if(mode==="github")return "preview";
 return report?"prepare":"inspect";
}

export type PreviewApi={cancelImport:()=>Promise<boolean>;previewImport:(input:string)=>Promise<ImportReport>;prepareImport:(input:string)=>Promise<void>};

/** What «معاينة» does, in order: drop any earlier session, check the input
 * without the network (`preview_import` never downloads), then start the
 * prepared preview (`prepare_import`, the step that clones a GitHub URL).
 * The caller follows the started preparation with `import_status`. A check
 * that fails stops before `prepare_import`, so nothing is downloaded.
 * `cancelled` is asked between the steps (0.11 item 1, review xr1 X1): once
 * the user cancelled, no later step starts, and a preparation that was
 * already sent when the cancel came is cancelled again. Returns whether a
 * preparation was started and is still wanted. */
export async function previewSource(api:PreviewApi,input:string,cancelled:()=>boolean=()=>false):Promise<boolean>{
 await api.cancelImport();
 if(cancelled())return false;
 await api.previewImport(input);
 if(cancelled())return false;
 return startPreparation(api,input,cancelled);
}

async function startPreparation(api:PreviewApi,input:string,cancelled:()=>boolean):Promise<boolean>{
 await api.prepareImport(input);
 if(!cancelled())return true;
 // The cancel may have reached core before the job it was meant to stop.
 await api.cancelImport();
 return false;
}

/** The dialog's calls to core that start or stop a preparation. `cancel` is
 * the dialog's «إلغاء», its close button and Escape: it marks every step
 * still running as cancelled before it asks core to stop the job, so a step
 * that finishes after it starts nothing more. Opening the dialog, or making
 * the session, calls nothing. */
export function importSession(api:PreviewApi){
 let cancels=0;
 const watch=()=>{const seen=cancels;return()=>cancels!==seen;};
 return {
  /** «معاينة» in the GitHub mode. */
  preview:(input:string)=>previewSource(api,input,watch()),
  /** «تحضير المصدر ومعاينته» in the add mode. */
  prepare:(input:string)=>startPreparation(api,input,watch()),
  /** True when core stopped the session (the dialog then closes). */
  cancel:()=>{cancels++;return api.cancelImport();},
 };
}

// Same test as core's `sources::is_remote`: the only remote source core
// accepts is a GitHub URL.
export function isRemoteSource(source:string){return source.includes("://")||source.startsWith("git@");}

export type DescriptionNote="review"|"automatic"|"unknown";
export type InstallResult={ids:string[];description:DescriptionNote;pinned:boolean};
/** Review xr1 X2 (owner, RC1 decision 3): the same rule as core
 * (`sources.rs`, `github`): a link whose ref (`tree/<ref>` or `blob/<ref>`)
 * is 40 or 64 hex digits is saved pinned to that commit (`tracking_kind =
 * "commit"`), and a source update check never finds anything newer. */
export function pinnedToCommit(source:string):boolean{
 let parts:string[];
 try{const url=new URL(source);if(url.hostname!=="github.com")return false;parts=url.pathname.split("/").filter(Boolean);}catch{return false;}
 return (parts[2]==="tree"||parts[2]==="blob")&&/^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$/.test(parts[3]??"");
}
/** The text shown for each state of the setting (`import-i18n.ts`). */
export const DESCRIPTION_TEXT={review:"descriptionReview",automatic:"descriptionAutomatic",unknown:"descriptionUnknown"} as const;

/** The result the dialog shows after a GitHub install instead of closing.
 * Every new skill waits for classification (core writes
 * `classified_by = "pending"`). The description line follows the vault's
 * real `auto_approve_descriptions`: off, the proposed description waits for
 * review; on, it does not say so; unread, it names the setting only.
 * A folder or ZIP import, or one that added no new skill, keeps closing the
 * dialog as before (null). */
export function installResult(report:ImportReport,autoApprove:boolean|undefined):InstallResult|null{
 if(!report.committed||!report.imported.length||!isRemoteSource(report.source))return null;
 return {ids:[...report.imported],description:autoApprove===false?"review":autoApprove===true?"automatic":"unknown",pinned:pinnedToCommit(report.source)};
}

/** The vault's `auto_approve_descriptions` from its settings: off when the
 * line is absent, undefined when the settings could not be read. */
export function autoApproveFrom(settings:{config?:{auto_approve_descriptions?:boolean}|null}|undefined):boolean|undefined{
 return settings?.config?(settings.config.auto_approve_descriptions??false):undefined;
}

/** What the after-install view shows, in order (0.11 item 5). Each skill is
 * labelled with the vault's «بانتظار التصنيف» label and, when the dialog can
 * open it in the vault, offers «تابع التحديثات». */
export type InstalledView={title:string;intro:string;skills:{id:string;name:string;state:string;follow:string|null;pinned:string|null}[];description:string;followNote:string|null;done:string};
export function installedView(result:InstallResult,t:Record<string,string>,it:ImportText,canFollow:boolean):InstalledView{
 // X2 (owner, RC1 decision 3): a skill pinned to a commit has no updates to
 // follow, so the line «مثبّتة على commit محدد، فما لها تحديثات» takes the
 // place of the button, and the note about following updates is left out.
 return {title:it.installedTitle,intro:it.installedIntro,
  skills:result.ids.map(id=>({id,name:visibleName(id),state:labelFor(t,"pending"),follow:canFollow&&!result.pinned?it.follow:null,pinned:result.pinned?it.pinned:null})),
  description:it[DESCRIPTION_TEXT[result.description]],followNote:result.pinned?null:it.followNote,done:it.done};
}

/** 0.11 item 6 (review xr1 X4): the skills of a preview whose files arrived
 * as Git LFS pointers, from core's per-skill `lfs_pointers`. The general
 * SOURCE_LFS_POINTER notice stays; this names which skill it is about, and
 * its first files. Names and paths are shown escaped, as in the skill's card. */
export const LFS_FILES_SHOWN=5;
export type LfsNote={path:string;name:string;count:number;files:string[];more:number};
export function lfsNotes(report:ImportReport|undefined):LfsNote[]{
 return (report?.items??[]).filter(item=>item.lfs_pointers?.length).map(item=>{
  const files=item.lfs_pointers??[];
  return {path:item.path,name:visibleName(item.name||item.path),count:files.length,files:files.slice(0,LFS_FILES_SHOWN).map(visibleName),more:Math.max(0,files.length-LFS_FILES_SHOWN)};
 });
}
export function lfsText(messages:{lfsSkill:string;lfsMore:string},note:LfsNote):string{
 const files=note.files.join(", ")+(note.more?` ${messages.lfsMore.replace("{n}",String(note.more))}`:"");
 return messages.lfsSkill.replace("{name}",note.name).replace("{count}",String(note.count)).replace("{files}",files);
}
