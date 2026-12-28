import {formatScanTime,project} from './scanHistoryModel';
import {catalog,operators,type Operand,type Rule} from './scanner';

type Row=Record<string,any>;
const labelsFor=(rule?:Rule)=>rule?{
  [rule.left.name]:catalog[rule.left.name]?.label,
  [rule.right.name]:rule.right.name==='TREND'?'趋势线':catalog[rule.right.name]?.label,
}:{};
export const ruleText=(rule:Rule)=>project<string>(10,{rule,labels:labelsFor(rule),operator:operators[rule.op]});
export const ruleHint=(rule:Rule)=>project<string>(11,rule);
export function checkText(check:Row,rule:Rule|undefined,index:number){
  return project<string>(12,{rule,check,index,labels:labelsFor(rule),time:formatScanTime(check.left_time)});
}
export const periodName=(period:string)=>project<string>(13,period??'');
export const lineName=(line:string)=>project<string>(14,line??'');

export function auditHtml(job:Row){
  const plan=job.execution_plan||job.plan;
  if(!plan)return '';
  const labels:Record<string,string>={};
  // Preserve provider insertion order for dictionary-shaped fields.
  function operand(value:Operand){
    labels[value.name]=catalog[value.name]?.label;
    return {...value,params:Object.entries(value.params||{})};
  }
  const rules=plan.rules?.map((r:Rule)=>({...r,left:operand(r.left),right:operand(r.right)}));
  return project<string>(9,{
    plan:{...plan,rules},labels,operators,recorded:!!job.execution_plan,source:job.source,
    monitor_id:job.monitor_id,monitorName:job.monitor_snapshot?.name,
    snapshot:job.scope_snapshot,stamp:formatScanTime(job.scope_snapshot?.captured_at),
    targetGroups:job.scope_snapshot?.basis==='submission_watchlists'?[]:(job.targets||job.results||[]).map((t:Row)=>t.groups),
    sources:Object.entries(job.market_sources||{}),feed:job.market_feed,
  });
}
