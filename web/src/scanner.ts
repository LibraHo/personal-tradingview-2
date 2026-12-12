import {compute, type Bar} from './indicators';
import {indicatorEngine} from './indicatorMath';
import {macdStructure,macdDivergences} from './macdStructure';
import {catalog,operators,operand,defaultRule,type Rule} from './scannerEditor';

export type {Operand,Rule} from './scannerEditor';
export {catalog,operators,operand,defaultRule};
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
