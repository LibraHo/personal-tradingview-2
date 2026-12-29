import {markPanel,markThreshold,markEvent,type MarkMode} from './mainMarkModel';
import type {Bar,Indicator} from './indicators';
import type {SeriesMarkerBar,Time} from 'lightweight-charts';
import {macdDisplay} from './indicatorMath';
import {macdVisibility} from './macdVisibility';
import {macdDivergences,macdStructure,macdNearCross} from './macdStructure';
import {chartPulseVotes} from './sixpulseSignals';
import {sixPulseRows} from './sixpulse';
import {buySellFlags, kdjFlags, macdCrossFlags, pulseFlags} from './indicatorMarkRows';

export type {MarkMode} from './mainMarkModel';
type Values=Record<string,(number|null)[]>;
type Params=Record<string,any>;
export const markDefinitions=(name:string)=>markPanel(name).rows;

type Plan={
 active:boolean;structure:boolean;divergence:boolean;closed:boolean;limits:number;
 styles:Record<string,{mode:MarkMode;color:string}>;
};
type Marks={
 candles:Map<number,{rank:number;color:string}>;
 arrows:{index:number;key:string;up:boolean;color:string}[];
};
type Event={index:number;side:string;state:string};
type PaneSignal={index:number;text:string;marker:Omit<SeriesMarkerBar<Time>,'time'>};

// The chart and its settings panel must use the same display defaults.
// Keep the original calculation and any explicitly selected arrow/candle modes.
function chartModes(ind:Indicator,p:Params){
 const overrides=p.mainMarkModes;
 if(ind.name==='SIXPULSE_SIGNAL'){
  return {sixRed:'off',sixGreen:'off',downThree:'off',upThree:'off',...overrides};
 }
 if(ind.pane!=='main'){
  if(ind.name==='MACD')return {golden:'off',dead:'off',...overrides};
  if(ind.name==='KDJ')return {'低位金叉':'off','高位死叉':'off',...overrides};
 }
 return overrides;
}

export function markPlan(ind:Indicator,p:Params){
 return markEvent<Plan>({name:ind.name,colors:ind.colors,modes:chartModes(ind,p),confirm:p.confirm,
  limitGolden:p.limitGolden,limitDead:p.limitDead});
}

export function kdjThreshold(p:Params,key:'goldenBelow'|'deadAbove'){
 return markThreshold(p[key],key==='goldenBelow');
}

export function mainMarks(ind:Indicator,bars:Bar[],values:Values,p:Params):Marks{
 const plan=markPlan(ind,p);
 if(!plan.active)return {candles:new Map(),arrows:[]};
 const events:Event[]=[];
 if(plan.structure)events.push(...macdStructure(bars,values.macd,values.hist,p.strictStructure!==false));
 if(plan.divergence)events.push(...macdDivergences(bars,ind.name==='MACD'?values.macd:values.k));

 return projectMarks(ind,bars,values,p,plan,events);
}

function projectMarks(ind:Indicator,bars:Bar[],values:Values,p:Params,plan:Plan,events:Event[]):Marks{
 // Flags borrow the indicator module's memory. Copy them into the browser
 // module before another indicator call can reallocate the source buffer.
 let flags:Uint8Array;
 switch(ind.name){
  case 'MSIGM8':flags=buySellFlags(bars.length,values);break;
  case 'SIXPULSE':case 'SIXPULSE_SIGNAL':{
   const lines=ind.name==='SIXPULSE_SIGNAL'?chartPulseVotes(bars,values,p):values;
   flags=pulseFlags(Math.max(0,bars.length-Number(plan.closed)),lines,sixPulseRows);break;
  }
  case 'MACD':flags=macdCrossFlags(bars.length,values.hist);break;
  case 'KDJ':case 'KDJ_CANDLE':
   flags=kdjFlags(bars.length,values.k,values.d,false,kdjThreshold(p,'goldenBelow'),kdjThreshold(p,'deadAbove'),plan.limits);
   break;
  default:return {candles:new Map(),arrows:[]};
 }
 const result=markEvent<{missingStyle?:boolean;candles:[number,{rank:number;color:string}][];arrows:Marks['arrows']}>({action:'project',name:ind.name,colors:ind.colors,modes:chartModes(ind,p),events},flags);
 if(result.missingStyle)throw new TypeError("Cannot read properties of undefined (reading 'mode')");
 return {candles:new Map(result.candles),arrows:result.arrows};
}

export function macdPaneSignals(events:Event[],light:boolean,labels:boolean){
 return markEvent<PaneSignal[]>({action:'pane',events,light,labels});
}

type Wave='structure'|'divergence'|'nearCross';
type Layers={main:Wave[];pane:Wave[];labels:boolean;structure:boolean};
export function macdLayers(ind:Indicator,bars:Bar[],values:Values,p:Params,light:boolean,closedCount=bars.length){
 const plan=markPlan(ind,p);
 const {families,shown}=macdVisibility(p);
 const layers=markEvent<Layers>({action:'macd_layers',structure:plan.structure,
  divergence:plan.divergence,params:{...families,structureLabels:p.structureLabels}});
 // Both layers can use the same events. Keep the cache local to one render
 // so corrections to an older candle cannot reuse the previous waves.
 const cache:Partial<Record<Wave,Event[]>>={};
 const load:Record<Wave,()=>Event[]>={
  nearCross:()=>macdNearCross(values.hist),
  structure:()=>macdStructure(bars,values.macd,values.hist,p.strictStructure!==false,closedCount),
  divergence:()=>macdDivergences(bars,values.macd),
 };
 const collect=(names:Wave[])=>names.flatMap(name=>cache[name]??=load[name]());
 return {
  marks:plan.active?projectMarks(ind,bars,values,p,plan,collect(layers.main)):{candles:new Map<number,{rank:number;color:string}>(),arrows:[]},
  signals:layers.pane.length?macdPaneSignals(collect(layers.pane).filter(e=>shown.has(e.side+'.'+e.state)),light,layers.labels):null,
  structure:layers.structure,
  plotted:{...values,hist:macdDisplay(values.hist)} as Values,
 };
}

export function adhesionSignals(segments:{first:number;last:number;side:string}[],light:boolean){
 return markEvent<(PaneSignal&{last:number})[]>({action:'adhesion',segments,light});
}
