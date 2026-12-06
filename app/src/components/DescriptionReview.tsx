import { useMemo, useState } from "react";
import { Button } from "./ui/button";
import { descriptionDiff } from "../lib/presentation";
import { droppedCount, supportLines, unsupportedCount, type SentenceSupport } from "../lib/description-support";
import type { Text } from "../i18n";
export function DescriptionReview({original,proposed,support,t}:{original:string;proposed:string;support?:SentenceSupport[];t:Text}) {
  const [show,setShow]=useState(false);
  const diff = useMemo(() => descriptionDiff(original, proposed), [original, proposed]);
  const lines = supportLines(support, t.locale);
  const unsupported = unsupportedCount(support);
  const dropped = droppedCount(support);
  const ar = t.locale==="ar";
  return <div className="description-comparison" data-testid="description-comparison">
    <Button size="sm" variant="ghost" data-testid="toggle-description-diff" aria-pressed={show} onClick={()=>setShow(!show)}>{t.locale==="ar"?(show?"إخفاء الفروق":"إظهار الفروق"):(show?"Hide differences":"Show differences")}</Button>
    {show&&<p className="diff-legend"><span className="removed-key">{t.removedWords}</span><span className="added-key">{t.addedWords}</span></p>}
    <section><h3>{t.original}</h3><p dir="auto" data-testid="original-description">{!show?original:diff.original.map((part,i)=>part.changed?<del key={i}>{part.text}</del>:<span key={i}>{part.text}</span>)}</p></section>
    <section><h3>{t.suggested}</h3><p dir="auto" data-testid="proposed-description">{!show?proposed:diff.proposed.map((part,i)=>part.changed?<ins key={i}>{part.text}</ins>:<span key={i}>{part.text}</span>)}</p></section>
    {/* KIN-27: a new sentence without a quote from the skill is named with a warning. */}
    {unsupported>0&&<p role="status" className="support-warning" data-testid="support-warning" data-count={unsupported}>{ar?`${new Intl.NumberFormat("ar").format(unsupported)} من الجمل الجديدة بلا اقتباس حرفي من نص المهارة${show?"":"؛ تظهر في «إظهار الفروق»"}.`:`${unsupported} new sentence${unsupported===1?"":"s"} without a word-for-word quote from the skill${show?"":"; shown under Show differences"}.`}</p>}
    {/* Security re-review of 0.8 (N1): a sentence of the current description that the proposal leaves out. */}
    {dropped>0&&<p role="status" className="support-warning" data-testid="dropped-warning" data-count={dropped}>{ar?`حذف الوصف المقترح ${new Intl.NumberFormat("ar").format(dropped)} من جمل الوصف الحالي${show?"":"؛ تظهر في «إظهار الفروق»"}.`:`The proposed description leaves out ${dropped} sentence${dropped===1?"":"s"} of the current description${show?"":"; shown under Show differences"}.`}</p>}
    {show&&lines.length>0&&<section className="description-support" data-testid="description-support"><h3>{ar?(dropped>0?"الجمل الجديدة والمحذوفة":"الجمل الجديدة"):(dropped>0?"New and left-out sentences":"New sentences")}</h3><ul>{lines.map((line,i)=><li key={i} data-testid="support-sentence" data-supported={line.supported} data-dropped={line.dropped}>
      <p dir="auto" className="support-sentence">{line.sentence}</p>
      <p className="support-label">{line.label}</p>
      {line.hints.map(hint=><p key={hint} className="support-hint" data-testid="support-hint">{hint}</p>)}
      {line.quote!==null&&<p className="support-quote"><span>{line.quoteLabel}{line.file!==null&&<> (<bdi dir="ltr">{line.file}</bdi>)</>}: </span><q dir="auto" data-testid="support-quote">{line.quote}</q></p>}
    </li>)}</ul></section>}
  </div>;
}
