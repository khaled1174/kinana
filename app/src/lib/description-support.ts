// KIN-27 (owner, 2026-12-04; rule of 2026-12-05): every sentence of a
// proposed description that is not word for word in the original must be
// copied word for word as a whole sentence of the skill's SKILL.md or
// references/ (its quote). The quote and the file name are the agent's
// output: shown as text, never as markup or a link. `hints` name negation,
// restriction and condition words in the sentence: shown only, they never
// decide the approval.
export type SentenceSupport = {sentence:string;supported:boolean;reason_code?:string;file:string|null;quote:string|null;hints?:string[]};
// Security review of 0.8 (I2, then N1 in round 2): an item with
// ORIGINAL_SENTENCE_DROPPED is a sentence of the current description (the
// one the user chose, or the original) that the proposal leaves out; it is
// shown apart from the new sentences.
export type SupportLine = {sentence:string;supported:boolean;dropped:boolean;label:string;file:string|null;quote:string|null;quoteLabel:string;hints:string[]};
const DROPPED = "ORIGINAL_SENTENCE_DROPPED";
const labels = {
  ar: {
    supported: "مدعومة باقتباس حرفي من نص المهارة",
    QUOTE_MISSING: "تنبيه: لا يوجد اقتباس من نص المهارة يدعم هذه الجملة",
    QUOTE_NOT_FOUND: "تنبيه: الاقتباس غير موجود حرفيًا في الملف المذكور",
    QUOTE_TOO_SHORT: "تنبيه: الاقتباس أقصر من ثلاث كلمات و١٥ حرفًا",
    QUOTE_FILE_NOT_ALLOWED: "تنبيه: الملف المذكور ليس SKILL.md ولا ملفًا داخل references/",
    QUOTE_UNRELATED: "تنبيه: الاقتباس موجود في المهارة لكنه ليس الجملة نفسها حرفيًا",
    QUOTE_NOT_WHOLE_SENTENCE: "تنبيه: الجملة موجودة حرفيًا في الملف لكنها جزء من جملة أطول، لا جملة كاملة",
    NEGATION_NEEDS_REVIEW: "تنبيه: في الجملة أو الاقتباس أو ما حوله نفي أو نهي، أو الاقتباس جزء من جملة، فتحتاج مراجعة شخص",
    ORIGINAL_SENTENCE_DROPPED: "تنبيه: جملة من الوصف الحالي حذفها الوصف المقترح",
    quote: "الاقتباس",
    agentQuote: "اقتباس الوكيل",
    NEGATION: "تلميح: في الجملة نفي",
    RESTRICTION: "تلميح: في الجملة نهي أو قيد",
    CONDITION: "تلميح: في الجملة شرط",
    UNUSUAL_CHARACTERS: "تلميح: في الجملة محارف غير معتادة قد تخفي كلمة",
  },
  en: {
    supported: "Supported by a word-for-word quote from the skill",
    QUOTE_MISSING: "Warning: no quote from the skill supports this sentence",
    QUOTE_NOT_FOUND: "Warning: the quote is not word for word in the named file",
    QUOTE_TOO_SHORT: "Warning: the quote is shorter than three words and 15 characters",
    QUOTE_FILE_NOT_ALLOWED: "Warning: the named file is not SKILL.md or a file under references/",
    QUOTE_UNRELATED: "Warning: the quote is in the skill but is not the sentence itself, word for word",
    QUOTE_NOT_WHOLE_SENTENCE: "Warning: the sentence is word for word in the file, but only as part of a longer sentence there",
    NEGATION_NEEDS_REVIEW: "Warning: the sentence, its quote or the text around it carries a negation or a restriction, or the quote is only part of a sentence, so a person needs to review it",
    ORIGINAL_SENTENCE_DROPPED: "Warning: a sentence of the current description, left out of the proposed description",
    quote: "The quote",
    agentQuote: "The agent's quote",
    NEGATION: "Hint: the sentence holds a negation",
    RESTRICTION: "Hint: the sentence holds a prohibition or a restriction",
    CONDITION: "Hint: the sentence holds a condition",
    UNUSUAL_CHARACTERS: "Hint: the sentence holds unusual characters that could hide a word",
  },
};
type Code = "QUOTE_MISSING"|"QUOTE_NOT_FOUND"|"QUOTE_TOO_SHORT"|"QUOTE_FILE_NOT_ALLOWED"|"QUOTE_UNRELATED"|"QUOTE_NOT_WHOLE_SENTENCE"|"NEGATION_NEEDS_REVIEW"|"ORIGINAL_SENTENCE_DROPPED";
type Hint = "NEGATION"|"RESTRICTION"|"CONDITION"|"UNUSUAL_CHARACTERS";
const HINTS: Hint[] = ["NEGATION", "RESTRICTION", "CONDITION", "UNUSUAL_CHARACTERS"];
// New sentences without a quote; a dropped sentence of the original is not one.
export function unsupportedCount(support: SentenceSupport[]|undefined): number {
  return (support ?? []).filter(s => !s.supported && s.reason_code !== DROPPED).length;
}
export function droppedCount(support: SentenceSupport[]|undefined): number {
  return (support ?? []).filter(s => s.reason_code === DROPPED).length;
}
export function supportLines(support: SentenceSupport[]|undefined, locale: string): SupportLine[] {
  const w = labels[locale === "ar" ? "ar" : "en"];
  return (support ?? []).map(s => {
    const code = (s.reason_code && s.reason_code in w ? s.reason_code : "QUOTE_MISSING") as Code;
    // Only the known hints, each once, in Kinana's order; an unknown one is left out.
    const hints = HINTS.filter(hint => (s.hints ?? []).includes(hint)).map(hint => w[hint]);
    return {sentence: s.sentence, supported: s.supported, dropped: s.reason_code === DROPPED, label: s.supported ? w.supported : w[code], file: s.file, quote: s.quote, quoteLabel: s.supported ? w.quote : w.agentQuote, hints};
  });
}
