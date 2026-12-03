// 03 (owner, 2026-12-03): the test computes a preview's prompt_digest itself
// from the requests the fake Claude really received (classification-fixture
// saves each one), instead of trusting the product's own value.
import {existsSync,readdirSync,readFileSync} from 'node:fs';
import path from 'node:path';
import {blake3Hex} from './blake3.mjs';

// The fixed delimiter the estimate renders with (agent_runner.rs
// ESTIMATE_DELIMITER); a real request has a random one in its place.
export const ESTIMATE_DELIMITER='skill-00000000000000000000000000000000';

/** Saved prompt file names in arrival order. */
export function savedPrompts(dir){return existsSync(dir)?readdirSync(dir).filter(name=>name.endsWith('.txt')).sort():[];}
export const readPrompts=(dir,names)=>names.map(name=>readFileSync(path.join(dir,name),'utf8'));

/**
 * The digest a Claude or `auto` preview shows for these requests, as
 * agent_runner::batch_prompt_digest defines it: each request with the
 * estimate delimiter in place of its random one, BLAKE3 per skill ID, then
 * one BLAKE3 over "kinana-classify-prompts-v1\0" and every ID and digest,
 * each followed by "\0", in ID order.
 */
export function promptDigest(prompts){
 const perSkill=new Map();
 for(const prompt of prompts){
  const delimiter=prompt.match(/<(skill-[0-9a-f]{32})>/)?.[1];
  if(!delimiter)throw new Error('a request without its delimiter');
  const text=prompt.split(delimiter).join(ESTIMATE_DELIMITER);
  const marker='Additional untrusted data:\n',end=`\n</${ESTIMATE_DELIMITER}>`;
  const id=JSON.parse(text.slice(text.lastIndexOf(marker)+marker.length,text.lastIndexOf(end))).id;
  if(perSkill.has(id))throw new Error(`two requests for ${id}`);
  perSkill.set(id,blake3Hex(text));
 }
 const parts=['kinana-classify-prompts-v1',...[...perSkill.keys()].sort().flatMap(id=>[id,perSkill.get(id)])];
 return blake3Hex(Buffer.concat(parts.map(part=>Buffer.from(part+'\0','utf8'))));
}
