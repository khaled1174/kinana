// 0.6 V3: skills ranked by how many inspected projects enable them.
export type Spreading={name:string;id?:string;projects:unknown[]};

/** Most projects first; ties by visible name in the interface language, then ID. */
export function rankSpread<T extends Spreading>(items:T[],locale:string):T[]{
 const collator=new Intl.Collator(locale,{sensitivity:"base",numeric:true});
 return [...items].sort((a,b)=>b.projects.length-a.projects.length||collator.compare(a.name,b.name)||(a.id??"").localeCompare(b.id??""));
}

/** Fill {n} and {m} with locale digits. */
export function countText(template:string,n:number,m:number,locale:string):string{
 const format=new Intl.NumberFormat(locale);
 return template.replace("{n}",format.format(n)).replace("{m}",format.format(m));
}
