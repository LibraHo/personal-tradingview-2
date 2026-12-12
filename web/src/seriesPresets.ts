import {plotGeometry} from './plotGeometry';
import type {CandlestickStyleOptions,SeriesOptionsCommon,HistogramStyleOptions,LineStyleOptions} from 'lightweight-charts';

type Presets={
 common:SeriesOptionsCommon;
 candle:CandlestickStyleOptions & {color:string};
 histogram:HistogramStyleOptions;
 line:LineStyleOptions;
};
const catalog=new WeakMap<WebAssembly.Module,Presets>();
export function seriesPreset<T extends 'candle'|'histogram'|'line'>(module:WebAssembly.Module,name:T):SeriesOptionsCommon & Presets[T] {
 let presets=catalog.get(module);
 if(!presets){
  const engine=plotGeometry(module);
  const bytes=new Uint8Array(engine.memory.buffer,engine.series_presets(),engine.series_presets_size());
  presets=JSON.parse(new TextDecoder().decode(bytes)) as Presets;
  catalog.set(module,presets);
 }
 const {common}=presets;
 return Object.assign({},common,{priceFormat:{...common.priceFormat}},presets[name]);
}
