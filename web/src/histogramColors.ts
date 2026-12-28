import type {HistogramSeriesPartialOptions,LineSeriesPartialOptions,UTCTimestamp} from 'lightweight-charts';
import type {Bar,Indicator} from './indicators';
import type {CandleAppearance} from './candleAppearance';
import {browserInstance} from './browserModel';

type Colors=Record<string,string>;
type Plot={
 hidden:boolean;histogram:boolean;volume:boolean;mode:number;palette:string[];
 options:HistogramSeriesPartialOptions & LineSeriesPartialOptions;
};
type Engine={
 memory:WebAssembly.Memory;
 plot_input(size:number):number;
 plot_settings():number;
 plot_output():number;
 plot_role(mode:number,value:number,prior:number,direction:number,open:number,close:number):number;
 candle_side(open:number,close:number):number;
};
const encoder=new TextEncoder(),decoder=new TextDecoder();
let engine:Engine;
function wasm(){
 return engine??=browserInstance() as unknown as Engine;
}
function settings<T>(input:object):T{
 const api=wasm(),data=encoder.encode(JSON.stringify(input));
 const address=api.plot_input(data.length);
 new Uint8Array(api.memory.buffer,address,data.length).set(data);
 const size=api.plot_settings();
 return JSON.parse(decoder.decode(new Uint8Array(api.memory.buffer,api.plot_output(),size)));
}

export function selectedColor(colors:Colors|undefined,key:string,fallback:string):string {
 const value=colors?.[key];return value&&/^#[0-9a-f]{6}$/i.test(value)?value:fallback;
}
export function indicatorDefaultColor(name:string,label:string,index=0):string {
 return settings<string>({action:'default',name,label,index});
}

export type ReadoutColumn={key:string;label:string;color:string;histogram:boolean};
export function seriesPlan(ind:Pick<Indicator,'name'|'colors'>,keys:string[],plots?:object){
 return settings<{order:number[];columns:ReadoutColumn[]}>({
  action:'series',name:ind.name,colors:ind.colors,keys,plots:plots&&Object.entries(plots),
 });
}

export function plotSettings(ind:Pick<Indicator,'name'|'title'|'colors'|'params'>,label:string,index:number,
 appearance:CandleAppearance,separate:boolean,structure:boolean){
 const {name,title,colors,params}=ind;
 if(name==='DER'){
  const plot=settings<Plot>({name:'MACD',label:'hist',index,appearance,separate,structure:false,title,colors,params});
  return {...plot,palette:['#26a69a','#26a69a','#ef5350','#ef5350']};
 }
 return settings<Plot>({name,label,index,appearance,separate,structure,title,colors,params});
}

export function candleColor(fill:string[],bar:Pick<Bar,'open'|'close'>){
 return fill[wasm().candle_side(bar.open,bar.close)];
}

export function candleRows(bars:Bar[],forecast:number[],fill:string[]){
 return [
  ...bars.map(bar=>({time:bar.time as UTCTimestamp,open:bar.open,high:bar.high,low:bar.low,close:bar.close,color:candleColor(fill,bar)})),
  ...forecast.map(time=>({time:time as UTCTimestamp})),
 ];
}

export function volumePalette(appearance?:CandleAppearance,colors?:Colors){
 return settings<Plot>({name:'VOLUME',label:'volume',appearance,colors}).palette;
}

export function volumeRows(bars:Bar[],appearance:CandleAppearance,colors?:Colors,forecastTotal?:number){
 const palette=volumePalette(appearance,colors);
 return bars.map((bar,i)=>({time:bar.time as UTCTimestamp,value:bar.volume??undefined,color:candleColor(palette,bar),
  ...(i===bars.length-1&&forecastTotal!==undefined?{forecastTotal}:{})}));
}

type Sample=number|null;
type Row={time:UTCTimestamp;value?:number;color?:string};
export function plotRows(plot:Plot,bars:Bar[],values:Sample[],direction?:Sample[]){
 const {plot_role}=wasm(),rows:Row[]=[];
 for(let i=0;i<values.length;i++){
  const value=values[i]??NaN,bar=bars[i];
  const role=plot_role(plot.mode,value,values[i-1]??value,direction?.[i]??NaN,bar?.open,bar?.close);
  if(role===0)continue;
  const time=bar.time as UTCTimestamp;
  if(role===1)rows.push({time});
  else if(role===2)rows.push({time,value});
  else rows.push({time,value,color:plot.palette[role-3]});
 }
 return rows;
}

export function macdHistogramColor(value:number,previous:Sample|undefined,colors?:Colors){
 const {mode,palette}=settings<Plot>({name:'MACD',label:'hist',colors});
 const role=wasm().plot_role(mode,value,previous??NaN,NaN,NaN,NaN);
 return palette[role-3];
}
