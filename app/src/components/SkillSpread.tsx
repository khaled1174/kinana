import type { Spread, SpreadProject } from "../bridge";
import type { Text } from "../i18n";
import { projectMessages } from "../project-i18n";
import { visibleName } from "../lib/paths";
import { countText, rankSpread } from "../lib/skill-spread";
import { Badge } from "./ui/badge";
import { Button } from "./ui/button";
import { EmptyNotice } from "./common";
import { PathView } from "./PathView";
import { reasonText } from "../reasons";

/** 0.6 V3: every vault skill ranked by "enabled in N of M projects". */
export function SkillSpread({t,spread,onOpenProject}:{t:Text;spread:Spread;onOpenProject:(path:string)=>void}){
 const p=projectMessages[t.locale as "ar"|"en"];
 const number=(n:number)=>new Intl.NumberFormat(t.locale).format(n);
 const agent=(name:string)=>name==="claude"?t.claude:name==="cursor"?t.cursor:name==="codex"?t.codex:name;
 const projectList=(projects:SpreadProject[])=><ul className="spread-projects">{projects.map(project=><li key={project.path} data-testid="spread-project" data-path={project.path} data-agents={project.agents.join(",")}>
  <Button variant="link" size="sm" data-testid="spread-open-project" aria-label={`${p.spreadOpen}: ${visibleName(project.name)}`} onClick={()=>onOpenProject(project.path)}><bdi>{visibleName(project.name)}</bdi></Button>
  {project.agents.map(name=><Badge key={name} variant="outline">{agent(name)}</Badge>)}
  <p className="project-path"><PathView path={project.path}/></p>
 </li>)}</ul>;
 const skills=rankSpread(spread.skills,t.locale),local=rankSpread(spread.local,t.locale);
 return <section className="skill-spread" data-testid="skill-spread" data-scanned={spread.scanned} data-unscanned={spread.unscanned.length} aria-label={p.spread}>
  <p className="project-help">{p.spreadNote}</p>
  {skills.length?<ol className="spread-list" data-testid="spread-skills">{skills.map(skill=><li key={skill.id} className="spread-skill" data-testid="spread-skill" data-skill={skill.id} data-count={skill.projects.length}>
   <details><summary><strong dir="auto" title={skill.id}>{visibleName(skill.name)}</strong><span data-testid="spread-count">{countText(p.spreadCount,skill.projects.length,spread.scanned,t.locale)}</span></summary>{skill.projects.length>0&&projectList(skill.projects)}</details>
  </li>)}</ol>:<EmptyNotice title={p.spreadEmpty}/>}
  {spread.unscanned.length>0&&<section className="spread-section" data-testid="spread-unscanned"><h3>{p.spreadUnscanned} ({number(spread.unscanned.length)})</h3><ul>{spread.unscanned.map(project=><li key={project.path} data-testid="spread-unscanned-project" data-path={project.path} data-state={project.state}><bdi>{visibleName(project.name)}</bdi>{" "}<span className="notice">{project.state in p?p[project.state as keyof typeof p]:reasonText(project.state,t.locale)}</span><p className="project-path"><PathView path={project.path}/></p></li>)}</ul></section>}
  {local.length>0&&<section className="spread-section" data-testid="spread-local"><h3>{p.spreadLocal}</h3><p className="project-help">{p.spreadLocalNote}</p><ol className="spread-list">{local.map(item=><li key={item.name} className="spread-skill" data-testid="spread-local-skill" data-name={item.name} data-count={item.projects.length}>
   <details><summary><strong dir="auto">{visibleName(item.name)}</strong><span>{countText(p.spreadLocalCount,item.projects.length,spread.scanned,t.locale)}</span></summary>{projectList(item.projects)}</details>
  </li>)}</ol></section>}
 </section>;
}
