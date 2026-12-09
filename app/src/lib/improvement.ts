// 0.9 «اقترح تحسينًا» (SPEC «0.9 — اقترح تحسينًا»; proposal §3.2–§3.8 and
// §4): pure helpers for the window. Core decides everything (evidence,
// limits, the audit, the tokens, «ساءت»); these only say what to show and
// which control is open. Nothing here reads the meaning of agent text.
import {visibleName} from "./paths.ts";
import {fill} from "../health-i18n.ts";
import {improvementText, problemText} from "../improvement-i18n.ts";
import type {AgentLoad, HealthImprovement, ImprovementChecked, ImprovementEvidenceCheck, ImprovementHint, ImprovementProvider, ImprovementRevertPreview, ImprovementSentence, ImprovementTarget, SkillHealth} from "../bridge.ts";
import type {SentenceSupport} from "./description-support.ts";

/** The most added plus removed lines core computes a diff for
 * (`improvement::diff::MAX_DIFFERENCES` in crates/core). */
export const DIFF_LINE_LIMIT=1024;

/** Whether the skill has anything a proposal could be based on (proposal
 * §3.2): a Failed or Partly report, or a rule that fires. Without it the
 * button stays off with its reason and nothing is called (e4). Core checks
 * again when it estimates (IMPROVEMENT_NO_EVIDENCE). */
export function hasEvidence(health:Pick<SkillHealth,"reports"|"agent_load">):boolean{
 const {failed,partial}=health.reports.by_outcome;
 return failed+partial>0||health.agent_load.some(row=>row.findings.length>0);
}

/** «اقترح تحسينًا»: off with a visible reason when there is no evidence. */
export function proposeState(health:Pick<SkillHealth,"reports"|"agent_load">,busy:boolean,locale:string):{disabled:boolean;why:string|null}{
 if(!hasEvidence(health))return {disabled:true,why:improvementText(locale).noEvidence};
 return {disabled:busy,why:null};
}

/** The provider the estimate dialog starts with: the classification's saved
 * agent when it is Claude or Pi (Pi only while it is on), else Claude. The
 * dialog shows it and lets the user choose; core refuses anything else, and
 * there is no silent switch (F11). */
export function defaultProvider(savedAgent:string|undefined,piEnabled:boolean):ImprovementProvider{
 return savedAgent==="pi"&&piEnabled?"pi":"claude";
}
export function providerOptions(piEnabled:boolean):ImprovementProvider[]{return piEnabled?["claude","pi"]:["claude"];}

/** The waiting proposal's state as health reports it; `none` when absent. */
export function pendingState(improvement:HealthImprovement|undefined):HealthImprovement["pending"]{return improvement?.pending??"none";}

/** What the waiting-proposal line offers: review it, only discard it (made
 * for an earlier version), or nothing (none, or the file is unreadable). */
export function pendingActions(state:HealthImprovement["pending"]):{review:boolean;discard:boolean}{
 return {review:state==="pending",discard:state==="pending"||state==="stale"};
}

/** The approval control of the preview (proposal §3.6–§3.7): there is no
 * approve button without a preview token (`approvable` false); with a worse
 * audit it stays off until the box, unticked at first, is ticked. A round
 * the build would refuse because projects link the skill (`linkedBlock`,
 * owner 2026-12-08, decision أ) shows the box and approve, approve off. */
export function approveState(state:{previewToken:string|null;approvable:boolean;worse:boolean;understood:boolean;busy:boolean;linkedBlock?:boolean}):{shown:boolean;disabled:boolean}{
 const approvable=state.approvable&&state.previewToken!==null;
 return {shown:approvable||state.linkedBlock===true,disabled:!approvable||state.busy||(state.worse&&!state.understood)};
}

/** Core's code when the build would refuse the round: the skill becomes
 * risky while a project links it (approve.rs STAGE_EXPOSED). */
export const STAGE_EXPOSED="RISKY_STAGE_EXPOSED";
/** The preview cannot be approved only because projects link the skill. */
export function linkedBlock(checked:Pick<ImprovementChecked,"approvable"|"problems">|null|undefined):boolean{
 return !!checked&&!checked.approvable&&checked.problems.some(problem=>problem.code===STAGE_EXPOSED);
}
/** The linked projects' folder names, once each, in core's order. */
export function linkedProjectNames(linked:{project:string}[]):string[]{
 const names:string[]=[];
 for(const item of linked){const name=item.project.split("/").filter(Boolean).pop()??item.project;if(!names.includes(name))names.push(name);}
 return names;
}

/** The pending description the build would refuse (decision أ): the
 * linked projects' names to show, with «اعتماد» off; null when it can be
 * accepted. Core decides (`review::accept_exposed`); this only reads it. */
export function descriptionAcceptBlock(detail:{description_accept_blocked?:{reason_code:string;linked_projects:string[]}}):string[]|null{
 const blocked=detail.description_accept_blocked;
 if(!blocked||blocked.reason_code!==STAGE_EXPOSED)return null;
 return linkedProjectNames(blocked.linked_projects.map(project=>({project})));
}

function sameTarget(a:ImprovementTarget,b:ImprovementTarget):boolean{
 return a.kind===b.kind&&(a.kind!=="edit"||b.kind!=="edit"||a.index===b.index);
}
/** The evidence of one edit or of the description, in core's order. */
export function evidenceFor(checked:Pick<ImprovementChecked,"evidence">,target:ImprovementTarget):ImprovementEvidenceCheck[]{
 return checked.evidence.filter(item=>sameTarget(item.target,target));
}

/** The preview's hints for one replacement or the description (owner,
 * 2026-12-09: a hint only). A preview without hints (an older core) has none. */
export function hintsFor(preview:{hints?:readonly ImprovementHint[]},target:ImprovementTarget):ImprovementHint[]{
 return (preview.hints??[]).filter(item=>sameTarget(item.target,target));
}

/** Every reason the proposal cannot be approved: its problems, then each
 * piece of evidence that does not hold, with the edit it belongs to (1-based). */
export function blockers(checked:Pick<ImprovementChecked,"problems"|"evidence">):{target:ImprovementTarget;code:string;reason:string|null}[]{
 return [
  ...checked.problems.map(problem=>({target:problem.target,code:problem.code,reason:problem.reason as string|null})),
  ...checked.evidence.filter(item=>!item.verified).map(item=>({target:item.target,code:item.reason_code??"EVIDENCE_MISSING",reason:null})),
 ];
}

/** Where a problem or a piece of evidence belongs, for the window. */
export function targetLabel(target:ImprovementTarget,locale:string):string{
 const w=improvementText(locale);
 if(target.kind==="edit")return fill(w.edit,{n:target.index+1},locale);
 if(target.kind==="description")return w.descriptionTitle;
 return w.title;
}

/** The rule ids that fire in `rows`, each once, sorted. */
export function firedRules(rows:readonly AgentLoad[]|null):string[]{
 return [...new Set((rows??[]).flatMap(row=>row.findings.map(finding=>finding.rule)))].sort();
}
/** C18 and style before → after (proposal §3.2): every rule that fires on
 * either side, and on which. For display only. */
export function rulesChange(before:readonly AgentLoad[],after:readonly AgentLoad[]|null):{rule:string;before:boolean;after:boolean|null}[]{
 const was=new Set(firedRules(before)),now=after?new Set(firedRules(after)):null;
 return [...new Set([...was,...(now??[])])].sort().map(rule=>({rule,before:was.has(rule),after:now?now.has(rule):null}));
}

/** KIN-27's sentences of a proposed description, in the shape the existing
 * «إظهار الفروق» shows: no quote is asked for here, and a sentence of the
 * active description left out is marked as such. */
export function descriptionSupport(description:{sentences:ImprovementSentence[];dropped:ImprovementSentence[]}):SentenceSupport[]{
 const shown=(item:ImprovementSentence):SentenceSupport=>({sentence:item.sentence,supported:item.supported,reason_code:item.reason_code,hints:item.hints,file:null,quote:null});
 return [...description.sentences.map(shown),...description.dropped.map(item=>({...shown(item),supported:false,reason_code:"ORIGINAL_SENTENCE_DROPPED"}))];
}

// A hidden, control or unusual space character, as visibleName escapes it,
// except the tab and the plain space that diffs and indented text need.
const HIDDEN=/[\p{Cc}\p{Cf}\p{Z}\p{Default_Ignorable_Code_Point} -⁯￰-￻]/u;
/** Agent text in a diff or an edit, for a <pre>: line breaks and plain
 * spaces and tabs kept, every other hidden or control character shown in
 * the escaped form `\u{…}` (proposal §1.6 and §3.6). Never markup. */
export function visibleText(text:string):string{
 return text.split("\n").map(line=>Array.from(line).map(c=>c===" "||c==="\t"||c==="\r"?c:c==="\\"?"\\\\":HIDDEN.test(c)?`\\u{${c.codePointAt(0)!.toString(16)}}`:c).join("")).join("\n");
}
/** A replacement's `new` in the pieces the core marked: a word SKILL.md
 * lacks is `new` (owner, 2026-12-07; for the eye only, no rule reads it).
 * Pieces that do not join back to `text` are not trusted: the whole text is
 * then shown as one new piece, so nothing is shown unmarked by mistake. */
export function newPieces(text:string,pieces:readonly {text:string;new:boolean}[]|undefined):{text:string;new:boolean}[]{
 if(pieces&&pieces.map(piece=>piece.text).join("")===text)return pieces.map(piece=>({text:piece.text,new:piece.new}));
 return text===""?[]:[{text,new:true}];
}
/** A quote or a summary: one line per line, each as visibleName shows it. */
export function visibleLines(text:string):string[]{return text.split("\n").map(visibleName);}

/** How long each follow-up window is (proposal §4), in the largest whole unit. */
export function windowLength(seconds:number,locale:string):string{
 const w=improvementText(locale);
 if(seconds>=86_400)return fill(w.days,{n:Math.floor(seconds/86_400)},locale);
 if(seconds>=3_600)return fill(w.hours,{n:Math.floor(seconds/3_600)},locale);
 return fill(w.minutes,{n:Math.floor(seconds/60)},locale);
}

/** IMPROVEMENT_NO_LONGER_APPLIES: which round and replacement (core counts
 * from 0; the window from 1). */
export function noLongerAppliesPlace(place:{round:number;edit?:number;index?:number},locale:string):string{
 return fill(improvementText(locale).noLongerApplies,{round:place.round+1,edit:(place.edit??place.index??0)+1},locale);
}

/** Why IMPROVEMENT_NO_LONGER_APPLIES: the replacement's failure, and with
 * `protected_line` (0.10 item 5: applied again, it breaks the allow list)
 * the rule it breaks, in the words of the check's problems. */
export function noLongerAppliesReason(item:{reason:string;protected_reason?:string},locale:string):string{
 const why=problemText(item.reason,locale);
 return item.protected_reason?`${why}: ${problemText(item.protected_reason,locale)}`:why;
}

export type RevertView=
 |{kind:"ready";token:string;builtDiff:string|null;metaDiff:string|null}
 |{kind:"refused";files:{path:string;differsFromBuild:boolean;commits:{commit:string;subject:string;time:string}[]}[]}
 |{kind:"linked";names:string[]};
/** The revert preview (س3 أ): the differences and a token, or the refusal
 * IMPROVEMENT_CHANGED_SINCE with every changed file and the commits that
 * changed it since the approval (dist has none: it differs from a build). */
export function revertView(preview:ImprovementRevertPreview):RevertView{
 // The build would refuse the revert: the skill becomes risky while
 // projects link it (owner, 2026-12-08, decision أ).
 if(preview.reason_code===STAGE_EXPOSED)return {kind:"linked",names:linkedProjectNames((preview.linked_projects??[]).map(project=>({project})))};
 if(preview.reason_code||!preview.preview_token)return {kind:"refused",files:preview.changed.map(file=>({path:visibleName(file.path),differsFromBuild:file.commits.length===0,commits:file.commits.map(entry=>({commit:entry.commit.slice(0,12),subject:visibleName(entry.subject),time:entry.time}))}))};
 return {kind:"ready",token:preview.preview_token,builtDiff:preview.built_diff,metaDiff:preview.meta_diff};
}

/** The state SkillHealth reloads on: the source, and the improvement and
 * description saved in meta (an approval, a revert or an undo changes them
 * without changing the source). */
export function healthRevision(detail:{skill:{content_hash:string};metadata:{description:{approved_at:string|null;active:string};improvement?:{rounds:{approved_at:string}[]}}}):string{
 const rounds=detail.metadata.improvement?.rounds??[];
 return [detail.skill.content_hash,detail.metadata.description.active,detail.metadata.description.approved_at??"",rounds.length,rounds.at(-1)?.approved_at??""].join("|");
}
