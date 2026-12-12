import {workspaceView} from './workspaceModel';
import type {Indicator} from './indicators';

export type Source={id:string;name:string;title?:string;params:Record<string,any>};
export type Rule={left:string;op:string;right:string|number};
export type Group={join:'all'|'any';conditions:Rule[]};
export type Config={id?:string;name:string;symbol:string;period:string;mode:string;sources:Source[];buy:Group;sell:Group;cross_session:boolean;execution:Record<string,any>};
type Account={acc_id:string;trd_env:string};
type Unlock={acc_id:string;expires:number};
type Arm={id:string;acc_id:string;env:string;confirm:string};
function edit<T>(op:string,data:object={}){
 return workspaceView<T>('strategy_editor',{op,...data});
}
export const catalog=edit<{names:string[];lines:Record<string,string[]>;periods:string[];maximum:number;
 operators:[string,string][];condition:Rule;protection:object;bbi:number[]}>('catalog');
export const initial=(symbol:string,period:string,mode:string)=>edit<Config>('initial',{symbol,period,mode});
export const newIndicatorSource=(name:string,id:string)=>edit<Source>('source',{name,id});
export function importChart(indicators:Indicator[]){
 const rows=indicators.map(({name,title})=>({name,title}));
 const result=edit<{error:string}|{sources:(Omit<Source,'params'>&{index:number})[];buy:Group;sell:Group}>('import',{rows});
 if('error' in result)throw Error(result.error);
 const sources=result.sources.map(({index,...source})=>({...source,params:JSON.parse(indicators[index].params||'{}')}));
 return {...result,sources};
}
export function lineOptions(sources:Source[],series?:string[]){
 return edit<{value:string;label:string}[]>('options',{sources:sources.map(({id,name,title,params})=>({id,name,title,code:params.code})),series});
}
export function armState(id:string|undefined,acc:string,accounts:Account[],unlock:Unlock|undefined,confirmed:boolean|string,busy:boolean,now=Date.now()/1000){
 return edit<{locked:boolean;request:Arm|null;consent:string|null;confirmed:boolean}>('arm',{id,acc,accounts:accounts.map(({acc_id,trd_env})=>({acc_id,trd_env})),
  unlock:unlock&&{acc_id:unlock.acc_id,expires:unlock.expires},confirmed,busy,now});
}

export function sourceParameters(name:string,raw:string){
 return edit<{params:Record<string,any>;error?:never}|{params?:never;error:string}>('parameters',{name,raw});
}
type StrategyVersion={id:string;revision:number};
type SavedStrategy=StrategyVersion&{enabled:boolean;arm?:{expires:number}|null};
export function strategyLifetimes(items:SavedStrategy[],target:StrategyVersion|null,unlock?:Unlock,now=Date.now()/1000){
 const rows=items.map(({id,revision,enabled,arm})=>({id,revision,enabled,expires:arm?.expires}));
 return edit<{next:number|null;active:string[];valid:boolean}>('lifetimes',{
  rows,target:target&&{id:target.id,revision:target.revision},unlock:unlock?.expires,now,
 });
}
