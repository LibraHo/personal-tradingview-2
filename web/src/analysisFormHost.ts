import {browserInstance} from './browserModel';
import {periodNames,type PlanPeriod} from './tradeBookClient';
import type {Report} from './useBackgroundReport';

export type AnalysisOptions={enabled:boolean;comparisons?:PlanPeriod[];higher:PlanPeriod[];defaults:PlanPeriod[];indicators:Record<string,string>};
type Kernel={
 memory:WebAssembly.Memory;analysis_form_input(n:number):number;analysis_form_config():boolean;
 analysis_form_toggle(indicator:boolean,index:number,checked:boolean):void;analysis_form_flag(indicator:boolean,index:number):number;
 analysis_form_choices():number;analysis_form_selection():number;analysis_form_text():number;analysis_form_len():number;analysis_form_report():number;
};

export function analysisForm(){
 const kernel=browserInstance() as unknown as Kernel,encode=new TextEncoder(),decode=new TextDecoder();
 function input(value:unknown){
  const bytes=encode.encode(JSON.stringify(value)),ptr=kernel.analysis_form_input(bytes.length);
  new Uint8Array(kernel.memory.buffer,ptr,bytes.length).set(bytes);
 }
 function text(ptr:number){return decode.decode(new Uint8Array(kernel.memory.buffer,ptr,kernel.analysis_form_len()))}
 return {
  configure(data:AnalysisOptions,initial?:string[]){
   input({periods:(data.comparisons??data.higher??[]).map(p=>[p,periodNames[p]??'']),indicators:Object.entries(data.indicators??{}),defaults:data.defaults??[]});
   if(!kernel.analysis_form_config())throw Error('读取失败，请重试。');
   const selected=initial??['MACD','VOLUME'];
   Object.keys(data.indicators??{}).forEach((name,i)=>kernel.analysis_form_toggle(true,i,selected.includes(name)));
  },
  selection:()=>JSON.parse(text(kernel.analysis_form_selection())) as [PlanPeriod[],string[]],
  choices:()=>text(kernel.analysis_form_choices()),
  sync(root:HTMLElement,hint:HTMLElement,busy:boolean){
   root.querySelectorAll('fieldset').forEach(el=>{el.disabled=busy});
   root.querySelectorAll<HTMLInputElement>('input').forEach(el=>{
    const flags=kernel.analysis_form_flag(el.dataset.indicator==='1',Number(el.dataset.index));
    el.checked=Boolean(flags&1);el.disabled=Boolean(flags&2);
   });
   hint.textContent='只分析已收盘 K 线，完成后自动归档。';
  },
  toggle(el:HTMLInputElement){kernel.analysis_form_toggle(el.dataset.indicator==='1',Number(el.dataset.index),el.checked)},
  report(result:Report,us:boolean){
   const local=(stamp:string)=>new Date(stamp).toLocaleString('zh-CN',{hour12:false});
   const time=new Intl.DateTimeFormat('zh-CN',{timeZone:us?'America/New_York':'Asia/Shanghai',dateStyle:'short',timeStyle:'short'});
   input({analysis:result.analysis,started:local(result.started),completed:local(result.completed),us,
    indicators:result.indicators??[],coverage:result.coverage.map(f=>({...f,period:periodNames[f.period]??'',last:f.last===null?null:time.format(f.last*1000)}))});
   return text(kernel.analysis_form_report());
  }
 };
}
