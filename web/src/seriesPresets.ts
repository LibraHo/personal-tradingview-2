import {plotGeometry} from './plotGeometry';
import type {PriceLineOptions,CandlestickStyleOptions,SeriesOptionsCommon,HistogramStyleOptions,LineStyleOptions} from 'lightweight-charts';

type Presets={
 priceLine:PriceLineOptions;
 common:SeriesOptionsCommon;
 candle:CandlestickStyleOptions & {color:string};
 histogram:HistogramStyleOptions;
 line:LineStyleOptions;
};
const catalog=new WeakMap<WebAssembly.Module,Presets>();
function readPresets(module:WebAssembly.Module){
 let presets=catalog.get(module);
 if(!presets){
  const engine=plotGeometry(module);
  const bytes=new Uint8Array(engine.memory.buffer,engine.series_presets(),engine.series_presets_size());
  presets=JSON.parse(new TextDecoder().decode(bytes)) as Presets;
  catalog.set(module,presets);
 }
 return presets;
}
export function priceLinePreset(module:WebAssembly.Module){
 return {...readPresets(module).priceLine};
}
export function seriesPreset<T extends 'candle'|'histogram'|'line'>(module:WebAssembly.Module,name:T):SeriesOptionsCommon & Presets[T] {
 const presets=readPresets(module);
 const {common}=presets;
 return Object.assign({},common,{priceFormat:{...common.priceFormat}},presets[name]);
}

export function commonSeriesOptions(module:WebAssembly.Module){
 const {common}=readPresets(module);
 return {...common,priceFormat:{...common.priceFormat}};
}
