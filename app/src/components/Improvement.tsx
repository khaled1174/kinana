import { useEffect, useRef, useState } from "react";
import { improvementApi, settingsApi, asError, type CoreError, type HealthImprovement, type ImprovementEstimate, type ImprovementEvidenceCheck, type ImprovementHint, type ImprovementPreview, type ImprovementProvider, type ImprovementRevertPreview, type SkillHealth, type FollowWindow } from "../bridge";
import type { Text } from "../i18n";
import { fill, healthText, ruleText } from "../health-i18n";
import { improvementText, linkedProjectsText, problemText } from "../improvement-i18n";
import { reasonText } from "../reasons";
import { approveState, blockers, defaultProvider, linkedBlock, linkedProjectNames, STAGE_EXPOSED, descriptionSupport, DIFF_LINE_LIMIT, evidenceFor, hintsFor, newPieces, noLongerAppliesPlace, noLongerAppliesReason, pendingActions, pendingState, proposeState, providerOptions, revertView, rulesChange, targetLabel, visibleLines, visibleText, windowLength } from "../lib/improvement";
import { visibleName } from "../lib/paths";
import { Button } from "./ui/button";
import { Badge } from "./ui/badge";
import { Checkbox } from "./ui/checkbox";
import { Progress } from "./ui/progress";
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogDescription, DialogFooter } from "./ui/dialog";
import { Choice, ErrorNotice, labelFor } from "./common";
import { AuditDetails } from "./AuditDetails";
import { DescriptionReview } from "./DescriptionReview";
import { DiffText } from "./DiffText";
import { PathView } from "./PathView";
import { UiMark } from "./UiMark";

type Open = "estimate" | "preview" | "revert" | null;

/** 0.9 «اقترح تحسينًا» in «صحة المهارة» (proposal §3 and §4): the button,
 * the waiting proposal, and after an approval the follow-up and the revert.
 * `onReload` reads health again (the waiting proposal is local state);
 * `onVaultChange` refreshes the window after a commit (approval, revert). */
export function ImprovementPart({ id, health, t, onReload, onVaultChange }: { id: string; health: SkillHealth; t: Text; onReload: () => void; onVaultChange: () => void }) {
 const w = improvementText(t.locale);
 const [open, setOpen] = useState<Open>(null);
 const [busy, setBusy] = useState(false);
 const [error, setError] = useState<CoreError>();
 const improvement = health.improvement;
 const state = pendingState(improvement);
 const actions = pendingActions(state);
 const propose = proposeState(health, busy, t.locale);
 async function discard() {
  setBusy(true); setError(undefined);
  try { await improvementApi.discard(id); onReload(); } catch (e) { setError(asError(e)); } finally { setBusy(false); }
 }
 return <section className="health-part" data-testid="improvement-part" data-pending={state}>
  <h4>{w.title}</h4>
  <p className="notice">{w.help}</p>
  {error && <ErrorNotice error={error} t={t} />}
  <div className="button-row">
   <Button size="sm" variant="outline" data-testid="improvement-propose" disabled={propose.disabled} aria-describedby={propose.why ? "improvement-no-evidence" : undefined} onClick={() => setOpen("estimate")}>{w.propose}</Button>
  </div>
  {propose.why && <p className="notice" id="improvement-no-evidence" data-testid="improvement-no-evidence" data-reason="IMPROVEMENT_NO_EVIDENCE">{propose.why}</p>}
  {state !== "none" && <div role="status" className="notice" data-testid="improvement-pending" data-state={state}>
   <p>{state === "pending" ? w.pendingLine : state === "stale" ? w.staleLine : w.unreadableLine}</p>
   {(actions.review || actions.discard) && <div className="button-row">
    {actions.review && <Button size="sm" data-testid="improvement-review" disabled={busy} onClick={() => setOpen("preview")}>{w.review}</Button>}
    {actions.discard && <Button size="sm" variant="ghost" data-testid="improvement-discard" disabled={busy} onClick={() => void discard()}>{w.discard}</Button>}
   </div>}
  </div>}
  {improvement && improvement.rounds > 0 && <FollowUpView improvement={improvement} t={t} onRevert={() => setOpen("revert")} />}
  {open === "estimate" && <EstimateDialog id={id} t={t} onClose={() => { setOpen(null); onReload(); }} onProposal={() => { onReload(); setOpen("preview"); }} />}
  {open === "preview" && <PreviewDialog id={id} t={t} onClose={() => { setOpen(null); onReload(); }} onApproved={() => { setOpen(null); onVaultChange(); onReload(); }} />}
  {open === "revert" && <RevertDialog id={id} t={t} onClose={() => setOpen(null)} onReverted={() => { setOpen(null); onVaultChange(); onReload(); }} />}
 </section>;
}

/** The follow-up of the last approved round (proposal §4): before and after
 * in two windows of the same length, «ساءت» by core's count rule, the
 * copies not activated again, a rule that no longer applies, and the revert
 * button, always shown. */
function FollowUpView({ improvement, t, onRevert }: { improvement: HealthImprovement; t: Text; onRevert: () => void }) {
 const w = improvementText(t.locale), h = healthText(t.locale);
 const follow = improvement.follow_up;
 const number = (n: number) => new Intl.NumberFormat(t.locale).format(n);
 const row = (name: "before" | "after", counts: FollowWindow) => <tr data-testid={`follow-${name}`} data-total={counts.total} data-failed={counts.failed} data-partial={counts.partial} data-worked={counts.worked}>
  <th scope="row">{w[name]}</th><td>{number(counts.total)}</td><td>{number(counts.failed)}</td><td>{number(counts.partial)}</td><td>{number(counts.worked)}</td>
 </tr>;
 return <div className="improvement-follow" data-testid="improvement-follow" data-rounds={improvement.rounds}>
  <h4>{w.followTitle}</h4>
  {improvement.no_longer_applies && <p role="status" className="support-warning" data-testid="improvement-no-longer-applies" data-reason={improvement.no_longer_applies.code}>{reasonText(improvement.no_longer_applies.code, t.locale)}{" "}<UiMark />{" "}{noLongerAppliesPlace(improvement.no_longer_applies, t.locale)}: {noLongerAppliesReason(improvement.no_longer_applies, t.locale)}</p>}
  {follow && <>
   <p>{w.approvedAt}{" "}<time dateTime={follow.approved_at}>{new Date(follow.approved_at).toLocaleString(t.locale)}</time>{" "}<UiMark />{" "}{w.window}: <bdi data-testid="improvement-window" data-seconds={follow.window_seconds}>{windowLength(follow.window_seconds, t.locale)}</bdi></p>
   {follow.worse && <p role="alert" className="support-warning" data-testid="improvement-worse-notice">{w.worseNotice}</p>}
   <table className="evals-table" data-testid="improvement-follow-counts"><thead><tr><th></th><th>{w.total}</th><th>{h.failed}</th><th>{h.partial}</th><th>{h.worked}</th></tr></thead><tbody>{row("before", follow.before)}{row("after", follow.after)}</tbody></table>
   {follow.stale_copies.length > 0 && <div data-testid="improvement-stale-copies"><p className="notice">{w.staleCopies}</p><ul>{follow.stale_copies.map(copy => <li key={`${copy.project}\0${copy.agent}`} data-testid="improvement-stale-copy" data-agent={copy.agent}><PathView path={copy.project} />{" "}<UiMark />{" "}<bdi>{copy.agent}</bdi></li>)}</ul></div>}
  </>}
  <div className="button-row"><Button size="sm" variant="outline" data-testid="improvement-revert" onClick={onRevert}>{w.revert}</Button></div>
 </div>;
}

/** The estimate, then the one call after the user confirms it with its
 * token (proposal §3.4). Nothing is sent before «أرسل الطلب». */
function EstimateDialog({ id, t, onClose, onProposal }: { id: string; t: Text; onClose: () => void; onProposal: () => void }) {
 const w = improvementText(t.locale);
 const [piEnabled, setPiEnabled] = useState(false);
 const [provider, setProvider] = useState<ImprovementProvider>();
 const [estimate, setEstimate] = useState<ImprovementEstimate>();
 const [error, setError] = useState<CoreError>();
 const [running, setRunning] = useState(false);
 const [outcome, setOutcome] = useState<string | null>();
 const active = useRef(true);
 useEffect(() => {
  active.current = true;
  void settingsApi.read().then(settings => {
   if (!active.current) return;
   const pi = settings.config?.classification_pi?.enabled ?? false;
   setPiEnabled(pi); setProvider(defaultProvider(settings.config?.classification_agent, pi));
  }).catch(e => { if (active.current) { setError(asError(e)); setProvider("claude"); } });
  return () => { active.current = false; };
 }, []);
 useEffect(() => {
  if (!provider) return;
  let current = true; setEstimate(undefined); setError(undefined); setOutcome(undefined);
  void improvementApi.estimate(id, provider).then(value => { if (current) setEstimate(value); }).catch(e => { if (current) setError(asError(e)); });
  return () => { current = false; };
 }, [id, provider]);
 async function run() {
  if (!estimate || !provider) return;
  setRunning(true); setError(undefined); setOutcome(undefined);
  try {
   const ran = await improvementApi.run(id, provider, estimate.token);
   if (!active.current) return;
   if (ran.pending) { onProposal(); return; }
   setOutcome(ran.reason_code);
  } catch (e) { if (active.current) setError(asError(e)); }
  finally { if (active.current) setRunning(false); }
 }
 async function close() {
  if (running) { try { await improvementApi.cancel(); } catch (e) { setError(asError(e)); } return; }
  onClose();
 }
 const number = (n: number) => new Intl.NumberFormat(t.locale).format(n);
 const providerName = (name: string) => name === "pi" ? "Pi" : "Claude";
 return <Dialog open onOpenChange={value => { if (!value) void close(); }}><DialogContent className="improvement-dialog" data-testid="improvement-estimate" closeLabel={t.close} showCloseButton={!running}>
  <DialogHeader><DialogTitle>{w.estimateTitle}{" "}<UiMark />{" "}<bdi>{visibleName(id)}</bdi></DialogTitle><DialogDescription>{w.estimateIntro}</DialogDescription></DialogHeader>
  {error && <ErrorNotice error={error} t={t} />}
  {provider && <Choice label={w.provider} testId="improvement-provider" value={provider} disabled={running} options={providerOptions(piEnabled).map(value => ({ value, label: providerName(value) }))} onChange={value => setProvider(value as ImprovementProvider)} />}
  {!estimate && !error && <p role="status">{t.loading}</p>}
  {estimate && <div className="improvement-estimate" data-testid="improvement-estimate-body" data-provider={estimate.provider} data-preliminary={estimate.preliminary}>
   <dl>
    <dt>{w.provider}</dt><dd data-testid="improvement-estimate-provider">{providerName(estimate.provider)}</dd>
    <dt>{w.model}</dt><dd><bdi dir="ltr" data-testid="improvement-model">{estimate.model || w.modelDefault}</bdi></dd>
    <dt>{w.tokens}</dt><dd data-testid="improvement-tokens" data-total={estimate.total_input_tokens}>{fill(w.tokensLine, { total: estimate.total_input_tokens, fixed: estimate.fixed_tokens, variable: estimate.variable_tokens }, t.locale)}</dd>
    <dt>{w.retryLimit}</dt><dd data-testid="improvement-retry-limit">{number(estimate.retry_limit_input_tokens)}</dd>
   </dl>
   {estimate.preliminary && <p className="notice" data-testid="improvement-preliminary">{w.preliminary}</p>}
   {estimate.calibrated && <p className="notice">{w.calibrated}</p>}
   <h4>{w.sentReports}</h4>
   {estimate.reports.length ? <ul>{estimate.reports.map(report => <li key={report} data-testid="improvement-sent-report" data-report={report}><bdi dir="ltr">{visibleName(report)}</bdi></li>)}</ul> : <p className="notice">{w.none}</p>}
   <h4>{w.sentRules}</h4>
   {estimate.rules.length ? <ul>{estimate.rules.map(rule => <li key={rule} data-testid="improvement-sent-rule" data-rule={rule}><bdi className="rule-id">{rule}</bdi>{" "}<span>{ruleText(rule, t.locale)}</span></li>)}</ul> : <p className="notice">{w.none}</p>}
   <p className="notice">{w.sentNote}</p>
   {estimate.replaces_pending && <p role="status" data-testid="improvement-replaces">{w.replaces}</p>}
  </div>}
  {running && <div role="status" data-testid="improvement-running"><p>{w.running}</p><Progress aria-label={t.progress} /></div>}
  {outcome !== undefined && <p role="status" data-testid="improvement-no-proposal" data-reason={outcome ?? ""}>{w.noProposal}{outcome && <>{" "}<UiMark />{" "}{reasonText(outcome, t.locale)}</>}</p>}
  <DialogFooter>
   {running ? <Button variant="outline" data-testid="improvement-stop" onClick={() => void close()}>{w.stop}</Button> : <Button variant="outline" data-testid="improvement-estimate-cancel" onClick={onClose}>{t.cancel}</Button>}
   <Button data-testid="improvement-confirm-run" disabled={!estimate || running} onClick={() => void run()}>{w.confirmRun}</Button>
  </DialogFooter>
 </DialogContent></Dialog>;
}

/** One piece of evidence and what core found (proposal §3.2): a report's
 * quote as raw text with its agent, project, time and outcome, or a rule
 * with its text, source and reading date. */
function EvidenceItem({ item, t }: { item: ImprovementEvidenceCheck; t: Text }) {
 const w = improvementText(t.locale), h = healthText(t.locale);
 const evidence = item.evidence;
 const status = item.verified ? w.verified : reasonText(item.reason_code ?? "EVIDENCE_MISSING", t.locale);
 return <li className="improvement-evidence" data-testid="improvement-evidence" data-verified={item.verified} data-kind={evidence?.kind ?? "missing"} data-reason={item.reason_code ?? ""}>
  <p><Badge variant={item.verified ? "outline" : "secondary"}>{status}</Badge></p>
  {evidence?.kind === "report" && <>
   <p>{w.report}{" "}<bdi dir="ltr">{visibleName(evidence.report_id)}</bdi>{" "}<UiMark />{" "}{h[evidence.field]}</p>
   <blockquote className="raw-agent-text" dir="auto" data-testid="improvement-quote">{visibleLines(item.quote ?? evidence.quote).map((line, i) => <span key={i} className="raw-line">{line}</span>)}</blockquote>
   {item.report && <p className="notice"><bdi>{item.report.agent}</bdi>{" "}<UiMark />{" "}<PathView path={item.report.project} />{" "}<UiMark />{" "}<time dateTime={item.report.received_at}>{new Date(item.report.received_at).toLocaleString(t.locale)}</time>{" "}<UiMark />{" "}{item.report.outcome in h ? h[item.report.outcome as "failed" | "partial" | "worked"] : item.report.outcome}</p>}
  </>}
  {evidence?.kind === "rule" && <p>{w.rule}{" "}<bdi className="rule-id" dir="ltr">{visibleName(evidence.rule)}</bdi>{" "}<span>{ruleText(evidence.rule, t.locale)}</span>{item.rule?.source && <span className="finding-source">{" "}<UiMark />{" "}{h.source}: <bdi dir="ltr">{item.rule.source}</bdi>{item.rule.read_on && <>{" "}<UiMark />{" "}{h.readOn} <bdi>{item.rule.read_on}</bdi></>}</span>}</p>}
 </li>;
}

function EvidenceList({ items, t }: { items: ImprovementEvidenceCheck[]; t: Text }) {
 const w = improvementText(t.locale);
 return <div className="improvement-evidence-list"><h5>{w.evidence}</h5>{items.length ? <ul>{items.map((item, i) => <EvidenceItem key={i} item={item} t={t} />)}</ul> : <p className="notice">{reasonText("EVIDENCE_MISSING", t.locale)}</p>}</div>;
}

/** The waiting proposal checked again now (proposal §3.5–§3.7): the diff
 * with the shared diff view and its limit, each edit beside its evidence,
 * the audit before and after with the «أسوأ» box unticked, C18 before and
 * after, the description as «إظهار الفروق» shows it, the projects, and
 * approve or discard. Without a preview token there is no approve button. */
function PreviewDialog({ id, t, onClose, onApproved }: { id: string; t: Text; onClose: () => void; onApproved: () => void }) {
 const w = improvementText(t.locale);
 const [preview, setPreview] = useState<ImprovementPreview>();
 const [error, setError] = useState<CoreError>();
 const [busy, setBusy] = useState(false);
 const [understood, setUnderstood] = useState(false);
 const [nonce, setNonce] = useState(0);
 useEffect(() => {
  let current = true; setPreview(undefined); setUnderstood(false);
  void improvementApi.preview(id).then(value => { if (current) setPreview(value); }).catch(e => { if (current) setError(asError(e)); });
  return () => { current = false; };
 }, [id, nonce]);
 async function approve() {
  if (!preview?.preview_token) return;
  setBusy(true); setError(undefined);
  try { await improvementApi.apply(id, preview.preview_token, understood); onApproved(); }
  catch (e) { const failure = asError(e); setError(failure); if (failure.code === "IMPROVEMENT_PREVIEW_CHANGED") setNonce(n => n + 1); }
  finally { setBusy(false); }
 }
 async function discard() {
  setBusy(true); setError(undefined);
  try { await improvementApi.discard(id); onClose(); } catch (e) { setError(asError(e)); } finally { setBusy(false); }
 }
 const checked = preview?.checked;
 const control = approveState({ previewToken: preview?.preview_token ?? null, approvable: checked?.approvable ?? false, worse: preview?.worse ?? false, understood, busy, linkedBlock: linkedBlock(checked) });
 const audit = checked?.audit;
 const level = (value: string) => labelFor(t, value);
 const rules = checked ? rulesChange(checked.agent_load_before, checked.agent_load_after) : [];
 const problems = checked ? blockers(checked) : [];
 const providerName = (name: string) => name === "pi" ? "Pi" : "Claude";
 const arrow = t.locale === "ar" ? "←" : "→";
 return <Dialog open onOpenChange={value => { if (!value && !busy) onClose(); }}><DialogContent className="improvement-dialog" closeLabel={t.close} showCloseButton={!busy}>
  <DialogHeader><DialogTitle>{w.previewTitle}{" "}<UiMark />{" "}<bdi>{visibleName(id)}</bdi></DialogTitle><DialogDescription>{w.agentText}</DialogDescription></DialogHeader>
  {error && <ErrorNotice error={error} t={t} />}
  {!preview && !error && <p role="status">{t.loading}</p>}
  {preview && checked && <div className="improvement-preview" data-testid="improvement-preview" data-approvable={checked.approvable} data-worse={preview.worse}>
   <p className="notice">{w.madeBy}{" "}<bdi>{providerName(preview.provider)}</bdi>{preview.model && <>{" "}<UiMark />{" "}<bdi dir="ltr">{preview.model}</bdi></>}{" "}<UiMark />{" "}{w.madeAt}{" "}<time dateTime={preview.created_at}>{new Date(preview.created_at).toLocaleString(t.locale)}</time></p>
   <section><h4>{w.summary}</h4><p className="raw-agent-text" dir="auto" data-testid="improvement-summary">{visibleLines(checked.reply.summary).map((line, i) => <span key={i} className="raw-line">{line}</span>)}</p></section>
   {!checked.approvable && <section role="status" className="support-warning" data-testid="improvement-blockers"><p>{w.notApprovable}</p><ul>{problems.map((problem, i) => <li key={i} data-testid="improvement-blocker" data-code={problem.code}>{targetLabel(problem.target, t.locale)}: {reasonText(problem.code, t.locale)}{problem.reason === "linked_projects" && preview ? <>{" "}<UiMark />{" "}<span data-testid="improvement-linked-projects" data-projects={linkedProjectNames(preview.projects.linked).join("\n")}>{linkedProjectsText(linkedProjectNames(preview.projects.linked), t.locale)}</span></> : problem.reason && <>{" "}<UiMark />{" "}{problemText(problem.reason, t.locale)}</>}</li>)}</ul></section>}
   {audit && <section data-testid="improvement-audit">
    <h4>{w.auditTitle}</h4>
    <p><span data-testid="improvement-audit-before" data-level={audit.before.level}>{w.auditBefore}: {level(audit.before.level)}</span>{" "}<UiMark symbol={arrow} />{" "}<span data-testid="improvement-audit-after" data-level={audit.after.level}>{w.auditAfter}: {level(audit.after.level)}</span></p>
    {preview.worse && <div role="alert" className="support-warning" data-testid="improvement-worse">
     <p>{w.worse}</p>{audit.level_raised && <p>{w.levelRaised}</p>}
     <AuditDetails audit={{ ...audit.after, details: audit.worse_findings }} t={t} />
     {(audit.worse_omitted ?? 0) > 0 && <p className="notice" data-testid="improvement-worse-omitted">{fill(w.worseOmitted, { n: audit.worse_omitted ?? 0 }, t.locale)}</p>}
     {/* No box on a proposal that cannot be approved (S3, owner 2026-12-06: «بدون مربع «أفهم»»), except one the build refuses for linked projects: its reason shows above, approve stays off (owner 2026-12-08, decision أ). */}
     {control.shown && <label className="source-risk-consent"><Checkbox data-testid="improvement-understand-worse" checked={understood} disabled={busy} onCheckedChange={value => setUnderstood(value === true)} />{w.understandWorse}</label>}
    </div>}
   </section>}
   <section>
    <h4>{w.diffTitle}</h4>
    <p className="notice" data-testid="improvement-diff-limit" data-limit={DIFF_LINE_LIMIT}>{fill(w.diffLimit, { n: DIFF_LINE_LIMIT }, t.locale)}{checked.changed_lines !== null && <>{" "}<UiMark />{" "}{fill(w.diffChanged, { n: checked.changed_lines }, t.locale)}</>}</p>
    {checked.reply.edits.length === 0 ? <p className="notice">{w.noBodyChange}</p> : checked.diff !== null ? <DiffText text={visibleText(checked.diff)} testId="improvement-diff" /> : <p className="notice" data-testid="improvement-diff-missing">{w.diffMissing}</p>}
   </section>
   {checked.reply.edits.length > 0 && <p className="notice" data-testid="improvement-new-words-note"><mark className="improvement-new-word">{w.newWordSample}</mark>{" "}{w.newWords}</p>}
   {checked.reply.edits.map((edit, index) => <section key={index} className="improvement-edit" data-testid="improvement-edit" data-index={index}>
    <h4>{fill(w.edit, { n: index + 1 }, t.locale)}</h4>
    <div className="source-file-pair"><div><h5>{w.old}</h5><pre dir="ltr" data-testid="improvement-edit-old">{visibleText(edit.old)}</pre></div><div><h5>{w.new}</h5><pre dir="ltr" data-testid="improvement-edit-new">{newText(edit.new, preview.new_words[index])}</pre></div></div>
    <HintList items={hintsFor(preview, { kind: "edit", index })} t={t} />
    <EvidenceList items={evidenceFor(checked, { kind: "edit", index })} t={t} />
   </section>)}
   {checked.ignored_evidence > 0 && <p className="notice">{fill(w.ignored, { n: checked.ignored_evidence }, t.locale)}</p>}
   {checked.reply.description && <section data-testid="improvement-description">
    <h4>{w.descriptionTitle}</h4>
    {checked.description ? <DescriptionReview original={checked.description.active} proposed={checked.description.new} support={descriptionSupport(checked.description)} t={t} /> : <p className="raw-agent-text" dir="auto">{visibleLines(checked.reply.description.new).map((line, i) => <span key={i} className="raw-line">{line}</span>)}</p>}
    <HintList items={hintsFor(preview, { kind: "description" })} t={t} />
    <EvidenceList items={evidenceFor(checked, { kind: "description" })} t={t} />
   </section>}
   <section data-testid="improvement-rules">
    <h4>{w.rulesTitle}</h4>
    {rules.length ? <ul className="load-findings">{rules.map(rule => <li key={rule.rule} data-testid="improvement-rule" data-rule={rule.rule} data-before={rule.before} data-after={rule.after === null ? "" : rule.after}><bdi className="rule-id">{rule.rule}</bdi>{" "}{rule.before ? w.fires : w.clear}{" "}<UiMark symbol={arrow} />{" "}{rule.after === null ? "—" : rule.after ? w.fires : w.clear}{" "}<span className="notice">{ruleText(rule.rule, t.locale)}</span></li>)}</ul> : <p className="notice">{w.noRules}</p>}
   </section>
   <section data-testid="improvement-projects">
    <h4>{w.projectsTitle}</h4>
    <p data-testid="improvement-projects-linked" data-count={preview.projects.linked.length}>{fill(w.linked, { n: preview.projects.linked.length }, t.locale)}</p>
    <p data-testid="improvement-projects-copied" data-count={preview.projects.copied.length}>{fill(w.copied, { n: preview.projects.copied.length }, t.locale)}</p>
   </section>
  </div>}
  <DialogFooter>
   <Button variant="outline" data-testid="improvement-discard-proposal" disabled={busy || !preview && !error} onClick={() => void discard()}>{w.discard}</Button>
   {control.shown && <Button data-testid="improvement-approve" disabled={control.disabled} onClick={() => void approve()}>{w.approve}</Button>}
  </DialogFooter>
 </DialogContent></Dialog>;
}

/** Hints next to a replacement or the description (owner, 2026-12-09: a
 * hint only; approval and the audit do not read them). Text only. */
function HintList({ items, t }: { items: ImprovementHint[]; t: Text }) {
 const w = improvementText(t.locale);
 return <>{items.map((hint, i) => <p key={i} className="notice" data-testid="improvement-hint" data-code={hint.code}>{w.hint}{" "}<bdi dir="ltr">{visibleText(hint.word)}</bdi>{" "}{w.dotName}</p>)}</>;
}

/** A replacement's `new`, its words that SKILL.md lacks coloured (owner,
 * 2026-12-07). Text only, never markup. */
function newText(text: string, pieces: ImprovementPreview["new_words"][number] | undefined) {
 return newPieces(text, pieces).map((piece, i) => piece.new
  ? <mark key={i} className="improvement-new-word" data-testid="improvement-new-word">{visibleText(piece.text)}</mark>
  : <span key={i}>{visibleText(piece.text)}</span>);
}

/** «تراجع عن التحسين» (SPEC «التراجع»; س3 أ): the differences and a
 * confirmation with the preview's token, or the refusal naming every file
 * that changed since the approval and the commits that changed it. */
function RevertDialog({ id, t, onClose, onReverted }: { id: string; t: Text; onClose: () => void; onReverted: () => void }) {
 const w = improvementText(t.locale);
 const [preview, setPreview] = useState<ImprovementRevertPreview>();
 const [error, setError] = useState<CoreError>();
 const [busy, setBusy] = useState(false);
 const [nonce, setNonce] = useState(0);
 useEffect(() => {
  let current = true; setPreview(undefined);
  void improvementApi.revertPreview(id).then(value => { if (current) setPreview(value); }).catch(e => { if (current) setError(asError(e)); });
  return () => { current = false; };
 }, [id, nonce]);
 const view = preview ? revertView(preview) : undefined;
 async function confirm() {
  if (view?.kind !== "ready") return;
  setBusy(true); setError(undefined);
  try { await improvementApi.revert(id, view.token); onReverted(); }
  catch (e) { const failure = asError(e); setError(failure); if (failure.code === "IMPROVEMENT_PREVIEW_CHANGED" || failure.code === "IMPROVEMENT_CHANGED_SINCE") setNonce(n => n + 1); }
  finally { setBusy(false); }
 }
 return <Dialog open onOpenChange={value => { if (!value && !busy) onClose(); }}><DialogContent className="improvement-dialog" data-testid="improvement-revert-dialog" data-kind={view?.kind ?? ""} closeLabel={t.close} showCloseButton={!busy}>
  <DialogHeader><DialogTitle>{w.revertTitle}{" "}<UiMark />{" "}<bdi>{visibleName(id)}</bdi></DialogTitle><DialogDescription>{w.revertIntro}</DialogDescription></DialogHeader>
  {error && <ErrorNotice error={error} t={t} />}
  {!preview && !error && <p role="status">{t.loading}</p>}
  {preview && <p className="notice">{w.revertOf}{" "}<bdi dir="ltr" data-testid="revert-apply-commit">{preview.apply_commit.commit.slice(0, 12)}</bdi>{" "}<UiMark />{" "}<time dateTime={preview.apply_commit.time}>{new Date(preview.apply_commit.time).toLocaleString(t.locale)}</time></p>}
  {view?.kind === "refused" && <section role="alert" className="support-warning" data-testid="revert-refused" data-reason={preview?.reason_code ?? ""}>
   <p>{w.revertRefused}</p>
   <ul>{view.files.map(file => <li key={file.path} data-testid="revert-changed-file" data-path={file.path}><bdi dir="ltr">{file.path}</bdi>{file.differsFromBuild ? <>{" "}<UiMark />{" "}{w.revertDistDiffers}</> : <ul>{file.commits.map(entry => <li key={entry.commit} data-testid="revert-commit" data-commit={entry.commit}><bdi dir="ltr">{entry.commit}</bdi>{" "}<UiMark />{" "}<bdi dir="auto">{entry.subject}</bdi>{" "}<UiMark />{" "}<time dateTime={entry.time}>{new Date(entry.time).toLocaleString(t.locale)}</time></li>)}</ul>}</li>)}</ul>
  </section>}
  {view?.kind === "linked" && <section role="alert" className="support-warning" data-testid="revert-linked" data-reason={preview?.reason_code ?? ""} data-projects={view.names.join("\n")}><p>{reasonText(STAGE_EXPOSED, t.locale)}</p><p data-testid="improvement-linked-projects">{linkedProjectsText(view.names, t.locale)}</p></section>}
  {view?.kind === "ready" && preview && <section data-testid="revert-ready">
   <p className="notice" data-testid="revert-diff-limit">{fill(w.diffLimit, { n: preview.diff_line_limit }, t.locale)}</p>
   <h4>{w.builtTitle}</h4>{view.builtDiff !== null ? <DiffText text={visibleText(view.builtDiff)} testId="revert-built-diff" /> : <p className="notice">{w.diffMissing}</p>}
   <h4>{w.metaTitle}</h4>{view.metaDiff !== null ? <DiffText text={visibleText(view.metaDiff)} testId="revert-meta-diff" /> : <p className="notice">{w.diffMissing}</p>}
  </section>}
  <DialogFooter>
   <Button variant="outline" data-testid="revert-cancel" disabled={busy} onClick={onClose}>{t.cancel}</Button>
   {(view?.kind === "ready" || view?.kind === "linked") && <Button data-testid="improvement-confirm-revert" disabled={busy || view.kind !== "ready"} onClick={() => void confirm()}>{w.confirmRevert}</Button>}
  </DialogFooter>
 </DialogContent></Dialog>;
}
