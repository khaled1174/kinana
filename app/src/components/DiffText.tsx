/** A unified diff as untrusted text (SPEC §5.6): one text node in a <pre>,
 * left to right; no markup, no link that opens, nothing that runs. The
 * source update preview and «اقترح تحسينًا» (proposal §3.6) both show their
 * differences with it, and each states its own display limit. */
export function DiffText({text,testId}:{text:string;testId:string}){return <pre dir="ltr" data-testid={testId}>{text}</pre>;}
