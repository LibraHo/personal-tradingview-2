import {indicatorPane,type Indicator} from './indicators';

function canonical(value:unknown):unknown {
 if(Array.isArray(value))return value.map(canonical);
 if(value&&typeof value==='object')return Object.fromEntries(Object.entries(value).sort(([a],[b])=>a.localeCompare(b)).map(([key,v])=>[key,canonical(v)]));
 return value;
}

export function distinctIndicators(rows:Indicator[]) {
 const seen=new Set<string>();
 return rows.filter(row=>{
  const {id,params,...settings}=row;
  let inputs:unknown=params;
  try{inputs=JSON.parse(params)}catch{}
  const key=JSON.stringify(canonical({...settings,pane:indicatorPane(row),params:inputs}));
  if(seen.has(key))return false;
  seen.add(key);
  return true;
 });
}

export function hasIndicator(rows:Indicator[],name:string,title?:string) {
 return rows.some(row=>row.name===name&&(
  !['CUSTOM','PYTHON'].includes(name)||row.title?.trim().toLowerCase()===title?.trim().toLowerCase()
 ));
}

export function appendIndicator(rows:Indicator[],item:Indicator) {
 return hasIndicator(rows,item.name,item.title)?rows:[...rows,item];
}
