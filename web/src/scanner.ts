import {compute, type Bar} from './indicators';
import {indicatorEngine} from './indicatorMath';
import {macdStructure,macdDivergences} from './macdStructure';
import {tdxCatalog} from './tdxIndicators';

export type Operand = {name:string; line:string; params:Record<string,number>; value:number; scale?:number; offset?:number};
export type Rule = {name?:string; left:Operand; op:string; right:Operand; period?:string; offset?:number; temporal?:string; window?:number; min_count?:number; max_count?:number|null};
export const catalog:Record<string,{label:string; lines:string[]; params:Record<string,number>}> = {
  PRICE:{label:'价格 / 成交量',lines:['close','open','high','low','volume'],params:{}},
  NUMBER:{label:'固定数值',lines:[],params:{}},
  SMA:{label:'MA 均线',lines:['main'],params:{period:20}},
  EMA:{label:'EMA 指数均线',lines:['main'],params:{period:20}},
  SIXPULSE:{label:'六脉',lines:['REDS','GREENS','MACD','KDJ','RSI','LWR','BBI','MTM'],params:{fast:8,slow:13,signal:5,kdjPeriod:8,smoothK:3,smoothD:3,rsiFast:5,rsiSlow:13,lwrPeriod:13,lwrSmooth1:3,lwrSmooth2:3,bbi1:3,bbi2:6,bbi3:12,bbi4:24,mtmFast:5,mtmFastSmooth:3,mtmSlow:13,mtmSlowSmooth:8}},
  MFI:{label:'MFI 资金流量',lines:['main'],params:{period:14}},
  KC:{label:'肯特纳通道',lines:['upper','mid','lower'],params:{period:20,atrPeriod:10,multiplier:2}},
  TRIX:{label:'TRIX',lines:['main','signal'],params:{period:15,signal:9}},
  PPO:{label:'PPO',lines:['main','signal','hist'],params:{fast:12,slow:26,signal:9}},
  AROON:{label:'Aroon',lines:['up','down'],params:{period:25}},
  AO:{label:'AO 动量',lines:['hist'],params:{fast:5,slow:34}},
  KDJ:{label:'KDJ',lines:['k','d','j'],params:{period:9,smoothK:3,smoothD:3}},
 MACD:{label:'MACD',lines:['macd','signal','hist','顶部钝化','底部钝化','顶部结构','底部结构','顶部钝化消失','底部钝化消失','顶背离','底背离'],params:{fast:12,slow:26,signal:9}},
  RSI:{label:'RSI',lines:['main'],params:{period:14}},
  BOLL:{label:'布林带',lines:['upper','mid','lower'],params:{period:20,stddev:2}},
  VOLUME:{label:'成交量',lines:['volume','average'],params:{period:20}},
  DMI:{label:'DMI / ADX',lines:['plus_di','minus_di','adx'],params:{period:14}},
  VORTEX:{label:'Vortex · 涡旋指标',lines:['VI+','VI-'],params:{period:14}},
  ATR:{label:'ATR',lines:['main'],params:{period:14}},
};
Object.assign(catalog,Object.fromEntries(Object.entries(tdxCatalog).map(([name,item])=>[name,{label:item.label,lines:Object.keys(item.outputs).filter(k=>item.outputs[k]!==null),params:{}}])));
export const operators:Record<string,string>={gt:'大于',gte:'大于等于',lt:'小于',lte:'小于等于',eq:'等于',cross_above:'刚大于（上穿）',cross_below:'刚小于（下穿）',reach:'刚达到或超过',fall:'刚降至或低于',enter_eq:'刚等于（任一方向）',rise_eq:'刚从下方升至等于',fall_eq:'刚从上方降至等于'};
export function operand(name:string):Operand{return {name,line:catalog[name].lines[0]||'',params:{...catalog[name].params},value:6}}
export function defaultRule():Rule{return {left:operand('SIXPULSE'),op:'reach',right:operand('NUMBER')}}
type Source={name:string;line:string;params:Record<string,number>;side?:'top'|'bottom';state?:string};
type Point={ok:boolean;valid:boolean;left:number|null;right:number|null};

function indicatorValues(bars:Bar[],source:Source){
  const {name,line,params,side,state}=source;
  if(name==='PRICE')return bars.map(bar=>Number(bar[line as keyof Bar]));
  const result=compute(bars,name,JSON.stringify(params));
  if(result[line])return result[line];
  if(name!=='MACD')throw Error('指标输出不存在');
  const hits=bars.map(()=>0);
  const events=state==='divergence'?macdDivergences(bars,result.macd):macdStructure(bars,result.macd,result.hist);
  for(const event of events)if(event.side===side&&event.state===state)hits[event.index]=1;
  return hits;
}

export function scanBars(bars:Bar[],rules:Rule[],join:string,lookback:number,live:boolean){
  const engine=indicatorEngine();
  function read<T>(ptr:number):T{
    const bytes=new Uint8Array(engine.memory.buffer,ptr,engine.local_scan_size());
    const response=JSON.parse(new TextDecoder().decode(bytes));
    if(response.error)throw Error(response.error);
    return response;
  }
  const input=new TextEncoder().encode(JSON.stringify({rules,catalog:Object.keys(catalog)}));
  const ptr=engine.local_scan_input(input.length);
  new Uint8Array(engine.memory.buffer,ptr,input.length).set(input);
  const {sources}=read<{sources:Source[]}>(engine.local_scan_prepare(bars.length));
  sources.forEach((source,index)=>{
    // Indicator computation can grow WebAssembly memory. Bind the destination afterwards.
    const values=indicatorValues(bars,source);
    const offset=engine.local_scan_column(index);
    const column=new Float64Array(engine.memory.buffer,offset,bars.length);
    for(let i=0;i<column.length;i++)column[i]=values[i]??NaN;
  });
  const result=read<{match:boolean;index:number;checks:Point[]}>(
    engine.local_scan_search(join==='all',Math.max(0,Math.min(bars.length,lookback)),live));
  return {match:result.match,time:bars[result.index].time,checks:result.checks};
}
