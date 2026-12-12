import {markPanel,markThreshold,type Mark,type MarkMode} from './mainMarkModel';
import type {Bar,Indicator} from './indicators';
import {selectedColor} from './histogramColors';
import {macdDivergences,macdStructure} from './macdStructure';
import {sixPulseRows} from './sixpulse';
import {buySellFlags, kdjFlags, macdCrossFlags, pulseFlags} from './indicatorMarkRows';

export type {MarkMode} from './mainMarkModel';
type Values=Record<string,(number|null)[]>;
type Params=Record<string,any>;
export const markDefinitions=(name:string)=>markPanel(name).rows;

export function markStyle(def:Mark,params:Params,colors?:Indicator['colors']){
 const mode=params.mainMarkModes?.[def.key];
 return {mode:(mode==='arrow'||mode==='off'||mode==='candle'?mode:def.mode) as MarkMode,color:selectedColor(colors,def.key,def.color)};
}

export function kdjThreshold(p:Params,key:'goldenBelow'|'deadAbove'){
 return markThreshold(p[key],key==='goldenBelow');
}

type Hit={index:number;key:string};
function mainMarkHits(name:string,bars:Bar[],v:Values,p:Params,enabled:(key:string)=>boolean):Hit[]{
 const hits:Hit[]=[];
 const add=(index:number,key:string)=>hits.push({index,key});
 function collect(flags:Uint8Array, keys:readonly string[]){
  flags.forEach((mask,index)=>{
   if(mask)keys.forEach((key,bit)=>{if(mask & (1 << bit))add(index,key)});
  });
 }
 if(name==='MSIGM8'){
  collect(buySellFlags(bars.length,v), ['buyArrow','sellArrow']);
 }else if(name==='SIXPULSE'||name==='SIXPULSE_SIGNAL'){
  const closed=name==='SIXPULSE_SIGNAL'&&p.confirm!=='live';
  const count=Math.max(0,bars.length-Number(closed));
  collect(pulseFlags(count,v,sixPulseRows), ['sixRed','sixGreen','downThree','upThree','entry','exit']);
 }else if(name==='MACD'){
  collect(macdCrossFlags(bars.length,v.hist), ['golden','dead']);
  if(['topDull','bottomDull','topFormed','bottomFormed'].some(enabled)){
   for(const e of macdStructure(bars,v.macd,v.hist))if(e.state!=='cleared')add(e.index,e.side+(e.state==='formed'?'Formed':'Dull'));
  }
  if(['topDivergence','bottomDivergence'].some(enabled))for(const e of macdDivergences(bars,v.macd))add(e.index,e.side+'Divergence');
 }else if(name==='KDJ'||name==='KDJ_CANDLE'){
  const below=kdjThreshold(p,'goldenBelow'),above=kdjThreshold(p,'deadAbove');
  const limits=Number(p.limitGolden!==false)+2*Number(p.limitDead!==false);
  collect(kdjFlags(bars.length,v.k,v.d,false,below,above,limits),
          ['bottomDull','topDull','bottomFormed','topFormed','低位金叉','高位死叉']);
  if(['bottomDivergence','topDivergence'].some(enabled)){
   for(const e of macdDivergences(bars,v.k))add(e.index,e.side+'Divergence');
  }
 }
 return hits;
}

/** First configured row wins the candle within this indicator. Arrows remain independent. */
export function mainMarks(ind:Indicator,bars:Bar[],values:Values,p:Params){
 const defs=markDefinitions(ind.name);
 const styles=new Map(defs.map((d,rank)=>[d.key,{...d,...markStyle(d,p,ind.colors),rank}]));
 const candles=new Map<number,{rank:number;color:string}>(),arrows:{index:number;key:string;up:boolean;color:string}[]=[];
 if(defs.length&&[...styles.values()].some(s=>s.mode!=='off')){
  for(const {index,key} of mainMarkHits(ind.name,bars,values,p,key=>styles.get(key)!.mode!=='off')){
   const style=styles.get(key)!;
   if(style.mode==='arrow')arrows.push({index,key,up:style.up,color:style.color});
   if(style.mode==='candle'&&style.rank<(candles.get(index)?.rank??Infinity))candles.set(index,style);
  }
 }
 return {candles,arrows};
}

