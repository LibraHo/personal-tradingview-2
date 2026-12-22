import {workspaceView} from './workspaceModel';
import type {Indicator} from './indicators';

export type Period='1m'|'5m'|'15m'|'30m'|'60m'|'120m'|'240m'|'1d'|'1w'|'1mo';
type Pane='main'|'separate';
type Policy={pane:Pane;locked:boolean;bounds:{minValue:number;maxValue:number}|null};
type Metadata={pane:Pane;available:boolean;fixed?:string};
type Route={
 active:number[];capital:number[];python:number[];opening:number[];separateCount:number;
 resonanceName:string|null;resonanceUnavailable:boolean;mainSignal:boolean;paneSignal:boolean;
 needsRaw:boolean;raw:boolean;
};
function control<T>(op:string,data:object={}){
 return workspaceView<T>('indicator_control',{op,...data});
}
export const catalog=control<{
 periods:Period[];slots:number[];labels:Record<string,string>;long:string[];
 formula:string;inputs:string;names:string[];
}>('catalog');
export const periodLabel=(p:string)=>catalog.labels[p]||p;
export const isLongPeriod=(p:string)=>catalog.long.includes(p);
export const pinnedPeriods=(selected:unknown,target?:Period)=>control<Period[]>('pins',{selected,target});
export const toggleChartSlot=(selected:number[],target:number)=>control<number[]>('scope',{axis:'charts',selected,target});
export const togglePeriodScope=(selected:string[],target:Period)=>control<string[]>('scope',{axis:'periods',selected,target});
const policies=new Map<string,Policy>();
export function panePolicy(name:string,pane?:Pane,tdx?:Pane,advanced?:Pane){
 if(name==='PRICE_GAP'||name==='CHANLUN')return {pane:'main' as const,locked:true,bounds:null};
 if(name==='DER')return {pane:'separate' as const,locked:true,bounds:{minValue:-1,maxValue:1}};
 const key=[name,pane,tdx,advanced].join('|');
 let policy=policies.get(key);
 if(!policy){
  policy=control<Policy>('policy',{name,pane,tdx,advanced});
  policies.set(key,policy);
 }
 return policy;
}

export function routeIndicators(indicators:Indicator[],index:number,period:Period,history:boolean,
 adjustment:string|undefined,metadata:(indicator:Indicator)=>Metadata){
 const rows=indicators.map(ind=>({
  name:ind.name,visible:ind.visible,charts:ind.charts,periods:ind.periods,...metadata(ind),
 }));
 const route=control<Route>('route',{rows,index,period,history,adjustment});
 const collect=(indices:number[])=>indices.map(i=>indicators[i]);
 return {...route,active:collect(route.active),capital:collect(route.capital),
  python:collect(route.python),opening:collect(route.opening)};
}

export function newPythonInput(name:string,inputs:Record<string,number>){
 const keys=[...Object.keys(inputs),...Object.getOwnPropertyNames(Object.prototype)];
 return control<{error:string}|{name:string;value:number}>('input',{name,keys});
}
export const languageExample=(next:'formula'|'python',code:string)=>control<string>('language',{next,code});
export function prepareCustom(indicators:Indicator[],language:'formula'|'python',title:string,code:string,inputs:string){
 const rows=indicators.map(({name,title})=>({name,title}));
 const spec=control<{error:string}|{name:'PYTHON'|'CUSTOM';title:string;code:string}>('custom',{rows,language,title,code,inputs});
 if('error' in spec)throw Error(spec.error);
 return spec;
}
