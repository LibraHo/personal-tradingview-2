import {version,type IChartApi} from 'lightweight-charts';
import {plotGeometry} from './plotGeometry';

type SeriesKind = 'candles'|'histogram';
const customSources = new WeakMap<object,SeriesKind>();

// A custom plot row stores [last, maximum, minimum, last]. Keep the source
// type to recover the original candle open and exclude a histogram's baseline.
export function registerMagnetSource<T extends object>(api:T,kind:SeriesKind):T {
 const host=api as Record<string,object>;
 customSources.set(host._internal__series??host.ae,kind);
 return api;
}

type PriceScale=Record<string, (...args:number[])=>number|null|boolean>;
type Row={ [key:string]: readonly number[]|Record<string,number> };
type Bars=Record<string,(index:number)=>Row|null>;
type Source=Record<string,()=>PriceScale|Bars|Record<string,number>|boolean>;
type Pane=Record<string, (source?:Source)=>Source[]|PriceScale|boolean>;
type Align=(price:number,index:number,pane:Pane)=>number;

const development={
 model:'_private__model',magnet:'_private__magnet',align:'_internal_align',options:'_private__options',
 defaultScale:'_internal_defaultPriceScale',series:'_internal_series',overlay:'_internal_isOverlay',
 visible:'_internal_visible',scale:'_internal_priceScale',empty:'_internal_isEmpty',
 bars:'_internal_bars',row:'_internal_valueAt',value:'_internal_value',original:'_internal_data',
 first:'_internal_firstValue',toY:'_internal_priceToCoordinate',toPrice:'_internal_coordinateToPrice',
};
const production:typeof development={
 model:'sn',magnet:'Sd',align:'Pl',options:'yn',defaultScale:'kn',series:'Y_',overlay:'Gs',
 visible:'It',scale:'Ft',empty:'Zi',bars:'Un',row:'Mh',value:'Wt',original:'ue',
 first:'Lt',toY:'Nt',toPrice:'Tn',
};

export function installMagnet(chart:IChartApi,module:WebAssembly.Module) {
 const timeScale=chart.timeScale();
 const f=development.model in timeScale?development:production;
 type Magnet=Record<string,Align|{mode:number}>;
 const model=(timeScale as unknown as Record<string,Record<string,Magnet>>)[f.model];
 const magnet=model[f.magnet];
 if(version()!=='5.2.1'||typeof magnet?.[f.align]!=='function')throw Error('Unsupported crosshair magnet host '+version());
 const kernel=plotGeometry(module);
 magnet[f.align]=(price,index,pane)=>{
  const mode=(magnet[f.options] as {mode:number}).mode;
  if(mode===0)return price;
  const scale=pane[f.defaultScale]() as PriceScale;
  const base=scale[f.first]() as number|null;
  if(base===null)return price;
  const y=Number(scale[f.toY](price,base));
  const sources=pane[f.series]() as Source[];
  const pixels:number[]=[];
  for(const source of sources) {
   if(pane[f.overlay](source)||!source[f.visible]())continue;
   const sourceScale=source[f.scale]() as PriceScale;
   if(sourceScale[f.empty]())continue;
   const bars=source[f.bars]() as Bars;
   const row=bars[f.row](index);
   if(!row)continue;
   const anchor=(source[f.first]() as Record<string,number>)[f.value];
   const values=row[f.value] as readonly number[];
   const kind=customSources.get(source);
   let prices:readonly number[]=[values[3]];
   if(mode===3){
    const original=row[f.original] as Record<string,number>;
    if(kind==='candles')prices=[original.open,original.high,original.low,original.close];
    else if(kind!=='histogram')prices=values;
   }
   for(const value of prices)pixels.push(Number(sourceScale[f.toY](value,anchor)));
  }
  if(!pixels.length)return price;
  const pointer=kernel.magnet_positions(pixels.length);
  new Float64Array(kernel.memory.buffer,pointer,pixels.length).set(pixels);
  const nearest=kernel.magnet_nearest(y);
  return Number(scale[f.toPrice](nearest,base));
 };
}
