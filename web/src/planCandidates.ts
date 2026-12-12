import {workspaceView} from './workspaceModel';
import type {PlanCondition,PlanDetails,PlanLevels,PlanReference} from './tradePlanAnalysis';
import type {PlanPeriod} from './tradeBookClient';
import type {ReviewMarket} from './reviewClient';

type Strategy=NonNullable<PlanDetails['strategy']>;
type Reference=PlanReference&{condition?:PlanCondition};
type Group={name:string;kind:'structure'|'recorded'|'reference';indexes:number[];open:boolean};

export function planFields(market:ReviewMarket,strategy?:Strategy,structureMode?:PlanDetails['structure_mode']){
 return workspaceView<{
  strategy:Strategy;strategies:Strategy[];indicatorEntry:boolean;board:boolean;
  autoStructure:boolean;levelFields:[keyof PlanLevels,string][];currency:string;sessions:boolean;
  positiveMin:string;positionMin:string;positionMax:number;
 }>('plan_candidates',{op:'fields',market,strategy,structureMode});
}

export function planAvailability(key:string,current:string,available:string[],periods:string[],board:boolean,following:boolean){
 return workspaceView<{current:boolean;estimates:number[];references:boolean;follow:boolean}>(
  'plan_candidates',{op:'availability',key,current,available,periods,board,following});
}

export function candidateGroups(period:PlanPeriod,reference:PlanPeriod,auto:boolean,structure:PlanReference[],
 references:Reference[],labels:Partial<Record<keyof PlanLevels,string>>,levels?:PlanLevels){
 const recorded=Object.entries(labels).map(([key,label])=>({label,price:levels?.[key as keyof PlanLevels],period,bar_time:0}));
 const {groups,track}=workspaceView<{groups:Group[];track:number[]}>('plan_candidates',{
  op:'groups',period,reference,auto,structure:structure.map(row=>row.label),recorded:recorded.map(row=>row.price),
  references:references.map(row=>({label:row.label,source:row.condition?.source})),
 });
 return groups.map(({name,open,kind,indexes})=>({
  name,open,rows:indexes.map(index=>{
   if(kind==='structure')return {row:structure[index],source:null};
   if(kind==='recorded')return {row:recorded[index] as PlanReference,source:null};
   return {row:references[index],source:references[track[index]]};
  }),
 }));
}
