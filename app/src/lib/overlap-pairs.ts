// 0.6 V2 "Skills that may overlap": every candidate from `groups::discover`
// is shown as pairs, each with the existing reasons that belong to it.
export type OverlapCandidate={skill_ids:string[];category:string|null;reasons:string[]};
export type OverlapPair={key:string;ids:[string,string];category:string|null;reasons:string[]};
export type PairSkill={id:string;name?:string;role?:string;description?:string};
export type ReasonPart=
 |{code:"agent_overlap";from:string;to:string;legacy:boolean}
 |{code:"role_similarity";shared:number;union:number}
 |{code:null;raw:string};

export const SUMMARY_LIMIT=140;

/** The order-independent identity of a pair, as core stores it. */
export function pairKey(left:string,right:string):string{return left<right?`${left}+${right}`:`${right}+${left}`;}

function sorted(left:string,right:string):[string,string]{return left<right?[left,right]:[right,left];}

/** Read a core reason string by its existing code prefix. Unknown forms stay raw. */
export function reasonPart(reason:string):ReasonPart{
 const overlap=/^agent_overlap: (\S+) -> (\S+) \((.+)\)$/.exec(reason);
 if(overlap)return {code:"agent_overlap",from:overlap[1],to:overlap[2],legacy:overlap[3].startsWith("proposal.")};
 const role=/^role_similarity: (\d+) shared substantive tokens; Jaccard (\d+)\/(\d+) >= 0\.6$/.exec(reason);
 if(role)return {code:"role_similarity",shared:Number(role[1]),union:Number(role[3])};
 return {code:null,raw:reason};
}

/** A reason naming two skills belongs to that pair only; other reasons belong to every pair of their candidate. */
function belongs(reason:string,ids:[string,string]):boolean{
 const part=reasonPart(reason);
 return part.code!=="agent_overlap"||(ids.includes(part.from)&&ids.includes(part.to));
}

/** Split candidates into pairs, merging the same pair from several candidates. */
export function candidatePairs(candidates:OverlapCandidate[]):OverlapPair[]{
 const pairs=new Map<string,OverlapPair>();
 for(const candidate of candidates){
  const ids=[...new Set(candidate.skill_ids)];
  for(let i=0;i<ids.length;i++)for(let j=i+1;j<ids.length;j++){
   const pair=sorted(ids[i],ids[j]),key=pairKey(...pair);
   const reasons=candidate.reasons.filter(reason=>belongs(reason,pair));
   const known=pairs.get(key);
   if(known){for(const reason of reasons)if(!known.reasons.includes(reason))known.reasons.push(reason);if(known.category!==candidate.category)known.category=null;}
   else pairs.set(key,{key,ids:pair,category:candidate.category,reasons:[...reasons]});
  }
 }
 return [...pairs.values()];
}

/** At most `limit` characters (code points), an ellipsis included when cut. */
export function shortText(text:string,limit=SUMMARY_LIMIT):string{
 const characters=Array.from(text.replace(/\s+/g," ").trim());
 return characters.length<=limit?characters.join(""):`${characters.slice(0,limit-1).join("").trimEnd()}…`;
}

/** The skill's role, or a short description when it has none. */
export function pairSummary(skill:PairSkill|undefined):{kind:"role"|"description"|"none";text:string}{
 const role=skill?.role?.trim();
 if(role)return {kind:"role",text:shortText(role)};
 const description=skill?.description?.trim();
 return description?{kind:"description",text:shortText(description)}:{kind:"none",text:""};
}

/** Pairs still suggested, and those the user skipped (kept for "show again"). */
export function splitSkipped(pairs:OverlapPair[],skipped:{skill_ids:string[]}[]):{shown:OverlapPair[];skipped:OverlapPair[]}{
 const keys=new Set(skipped.filter(s=>s.skill_ids.length===2).map(s=>pairKey(s.skill_ids[0],s.skill_ids[1])));
 return {shown:pairs.filter(p=>!keys.has(p.key)),skipped:pairs.filter(p=>keys.has(p.key))};
}
