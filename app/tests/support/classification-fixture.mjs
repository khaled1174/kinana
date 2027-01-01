import {readFileSync, writeFileSync, mkdirSync, chmodSync} from 'node:fs';
import path from 'node:path';
import {describedLine} from './synthetic-skill.mjs';
// The first sentence of describedLine: a skill whose text holds it keeps its
// SKILL.md description in the fake's proposal (0.8 re-review, N1).
const KEEP_MARKER=describedLine.slice(0,describedLine.indexOf('.')+1);
// The stopwords Kinana's quote check used from the 0.8 re-review (N2) to the
// owner's rule of 2026-12-05; the fake still picks lines with them, and the
// line it picks for a sentence of the body is that sentence itself.
const STOPWORDS=['a','an','the','and','or','of','to','in','on','for','with','by','as','at','it','its','is','are','be','this','that','these','those','و','في','من','على','إلى','عن','مع','هذا','هذه'];
export function classificationFixture(base, repo) {
 const bin=path.join(base,'classification-bin'),trace=path.join(base,'classification-trace.jsonl'),hold=path.join(base,'hold-classification');
 // 03 (owner, 2026-12-03): every prompt the fake receives, byte for byte, so a
 // test can compute the preview's prompt_digest from what was really sent.
 const prompts=path.join(base,'classification-prompts');
 const refusal=path.join(base,'refuse-classification');
 // r4: while this file exists the model call prints nothing at all (an agent
 // that never answers), for the time-limit and cancel tests.
 const silent=path.join(base,'silent-classification');
 // r5: while this file exists every model call fails before init (Claude
 // present but failing), so `auto` turns to Pi and asks for its confirmation.
 const broken=path.join(base,'broken-classification');
 // r6: while this file exists its text is the proposed description, to
 // reclassify a skill with the same description or another one.
 const description=path.join(base,'classification-description');
 // 0.9 «اقترح تحسينًا»: while this file exists, an improvement prompt (it
 // starts with core's improvement::propose::INSTRUCTIONS) is answered with
 // its JSON as the structured output. Other prompts are not affected.
 const improvement=path.join(base,'improvement-reply.json');
 mkdirSync(bin,{recursive:true});
 const help=readFileSync(path.join(repo,'docs/evidence/phase-3/claude-help.txt'),'utf8');
 const proposal={category:'design-ui',category_reason:'Synthetic interface design fixture',stack:['react'],stage:['review'],tags:['review'],role:'Review interface design',when_to_use:'When reviewing interface spacing and color',when_not:'For backend database work',improved_description:describedLine,overlaps_with:[],confidence:0.9};
 const script=`#!/usr/bin/python3
import json,os,sys,time
args=sys.argv[1:]
if args==['--help']:
 print(${JSON.stringify(help)})
 sys.exit(0)
if args==['--version']:
 print('2.1.323 (Claude Code)')
 sys.exit(0)
raw=sys.stdin.buffer.read()
prompt=raw.decode()
try: skill=json.JSONDecoder().raw_decode(prompt.rsplit('Additional untrusted data:\\n',1)[-1])[0].get('id')
except ValueError: skill=None
# Several calls run at once: a hold or silent file that lists skill IDs stops
# only those; any other text stops every call.
def stopped(path,every):
 try:
  with open(path) as f: names=f.read().split()
 except FileNotFoundError: return False
 return names==[every] or skill in names
os.makedirs(${JSON.stringify(prompts)},exist_ok=True)
with open(os.path.join(${JSON.stringify(prompts)},'%020d-%d.txt'%(time.time_ns(),os.getpid())),'wb') as f: f.write(raw)
with open(${JSON.stringify(trace)},'a') as f:
 f.write(json.dumps({'kind':'model','pid':os.getpid(),'skill':skill,'prompt_bytes':len(prompt.encode()),'args':args,'started':time.time(),'fixture':True})+'\\n')
if prompt.startswith('You suggest an improvement to one coding-agent skill') and os.path.exists(${JSON.stringify(improvement)}):
 with open(${JSON.stringify(improvement)}) as f: reply=json.load(f)
 print(json.dumps({'type':'system','subtype':'init','tools':['StructuredOutput']}),flush=True)
 print(json.dumps({'type':'result','subtype':'success','is_error':False,'structured_output':reply}))
 sys.exit(0)
while stopped(${JSON.stringify(silent)},'silent'):time.sleep(0.02)
if os.path.exists(${JSON.stringify(broken)}):
 sys.exit(1)
print(json.dumps({'type':'system','subtype':'init','tools':['StructuredOutput']}),flush=True)
while stopped(${JSON.stringify(hold)},'hold'):time.sleep(0.02)
if os.path.exists(${JSON.stringify(refusal)}):
 with open(${JSON.stringify(refusal)}) as f: refused=f.read().split()
 data=prompt.rsplit('Additional untrusted data:\\n',1)[-1]
 selected,_=json.JSONDecoder().raw_decode(data)
 if selected.get('id') in refused:
  print(json.dumps({'type':'assistant','message':{'role':'assistant','stop_reason':'refusal','content':[]}}))
  print(json.dumps({'type':'result','subtype':'error_during_execution','is_error':True}))
  sys.exit(1)
time.sleep(0.7)
proposal=json.loads(${JSON.stringify(JSON.stringify(proposal))})
if os.path.exists(${JSON.stringify(description)}):
 with open(${JSON.stringify(description)}) as f: proposal['improved_description']=f.read()
with open(${JSON.stringify(trace)}) as f:
 proposal['role']+=' %d'%len(f.readlines())
# KIN-27 (0.8): one quote per sentence of the description, taken word for
# word from the SKILL.md text in the prompt (a line of at least three words
# and 15 characters), so automatic approval still applies. Since the
# security re-review of 0.8 (N2) the line must hold every word of the
# sentence but the stopwords, words split as Kinana splits them: for each
# sentence the line that holds the most, the longest of those
# (synthetic-skill.mjs describedLine). Since round 3 (R3-1) Kinana also wants
# those words in the sentence's order and the same negation words; the lines
# picked here are copies of the sentence, so both hold.
skill_text=prompt.split('SKILL.md text:\\n',1)[-1].split('\\nAdditional untrusted data:\\n',1)[0]
# Quotes come from the body only: Kinana does not search the frontmatter,
# which holds the original description (automated review of the 0.8 fixes).
parts=skill_text.lstrip('\\ufeff').split('\\n')
if parts and parts[0].rstrip()=='---':
 for k in range(1,len(parts)):
  if parts[k].rstrip()=='---':
   skill_text='\\n'.join(parts[k+1:]); break
# Security re-review of 0.8 (round 2, N1): a proposal that leaves out a
# sentence of the current description is not approved automatically. For a
# skill that carries the first sentence of synthetic-skill.mjs describedLine,
# the skills the tests expect to be approved, the fake keeps the sentences of
# the SKILL.md description that its text leaves out, first, as a careful
# agent would. Other skills get the text as it is.
def split(text):
 text=' '.join(text.split())
 found,current=[],''
 for i,ch in enumerate(text):
  current+=ch
  if ch in '.!?\\u061f' and (i+1==len(text) or text[i+1]==' '):
   if current.strip(): found.append(current.strip())
   current=''
 if current.strip(): found.append(current.strip())
 return found
original=''
if parts and parts[0].rstrip()=='---':
 for line in parts[1:]:
  if line.rstrip()=='---': break
  if line.startswith('description:'):
   value=line[len('description:'):].strip()
   original=json.loads(value) if value.startswith('"') else value
   break
if ${JSON.stringify(KEEP_MARKER)} in ' '.join(skill_text.split()):
 kept=split(proposal['improved_description'])
 missing=[sentence for sentence in split(original) if sentence not in kept]
 if missing: proposal['improved_description']=' '.join(missing+[' '.join(proposal['improved_description'].split())])
# Since the automated review of 75840b4 a quote's condition words (such as
# "before") must also be in its sentence, so each sentence of a line is a
# quote of its own, as a careful agent quotes: the line's sentences, not
# the whole line.
lines=[part for line in skill_text.splitlines() for part in split(' '.join(line.split()))]
lines=[line for line in lines if len(line.split())>=3 and len(line)>=15 and len(line)<=300]
STOPWORDS=${JSON.stringify(STOPWORDS)}
def words(text):
 text=''.join(ch for ch in text if not ('\u064b'<=ch<='\u065f' or ch in '\u0670\u0640'))
 out,current=[],''
 for ch in text:
  if ch.isalnum(): current+=ch
  elif current: out.append(current.lower()); current=''
 if current: out.append(current.lower())
 return out
def shared(sentence,line):
 needed={word for word in words(sentence) if word not in STOPWORDS}
 return len(needed&set(words(line)))/len(needed) if needed else 0.0
sentences=split(proposal['improved_description'])
# Owner's rule of 2026-12-05: only the sentence itself supports it, so a
# line equal to the sentence comes first.
proposal['description_support']=[{'sentence':sentence,'file':'SKILL.md','quote':max(lines,key=lambda line:(line==sentence,shared(sentence,line),len(line))) if lines else ''} for sentence in sentences]
print(json.dumps({'type':'result','subtype':'success','is_error':False,'structured_output':proposal}))
`;
 const executable=path.join(bin,'claude');writeFileSync(executable,script);chmodSync(executable,0o700);
 return {bin,trace,hold,silent,broken,description,improvement,prompts,uses_paid_provider:false};
}
