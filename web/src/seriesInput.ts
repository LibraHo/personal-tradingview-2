import type {IHorzScaleBehavior,Time} from 'lightweight-charts';
import {publicSeriesRow} from './seriesHistory';

type Host=Record<string,any>;
type Kernel={series_valid_input(value:number):boolean;series_color_fields(kind:number):number};
const development={
 layer:'_private__dataLayer',send:'_private__sendUpdateToChart',set:'_internal_setSeriesData',update:'_internal_updateSeriesData',
 pop:'_internal_popSeriesData',changed:'_private__onDataChanged',type:'_internal_seriesType',
};
const production:typeof development={layer:'ub',send:'gb',set:'og',update:'pg',pop:'wg',changed:'Qg',type:'bh'};
const limit=(Number.MAX_SAFE_INTEGER/100).toPrecision(16);

function checkRow(kind:string,row:Host,kernel:Kernel){
 if(kind==='Custom'||(row.open===undefined&&row.value===undefined))return;
 const ohlc=kind==='Candlestick'||kind==='Bar';
 for(const key of ohlc?['open','high','low','close']:['value']){
  const value=row[key];
  const name=kind+' series item data value'+(ohlc?' of '+key:'');
  if(typeof value!=='number')throw Error(`Assertion failed: ${name} must be a number, got=${typeof value}, value=${value}`);
  if(!kernel.series_valid_input(value))throw Error(`Assertion failed: ${name} must be between -${limit} and ${limit}, got=number, value=${value}`);
 }
}

export function installSeriesInput(chart:Host,api:Host,source:Host,kernel:Kernel,dev:boolean,axis:IHorzScaleBehavior<Time>){
 const f=dev?development:production;
 const layer=chart[f.layer];
 const project=publicSeriesRow(source[f.type](),kernel,dev);
 api.setData=(rows:Host[])=>{
  if(dev&&rows.length){
   let previous=axis.key(rows[0].time);
   for(let i=1;i<rows.length;i++){
    const current=axis.key(rows[i].time);
    if(!(previous<current))throw Error(`Assertion failed: data must be asc ordered by time, index=${i}, time=${current}, prev time=${previous}`);
    previous=current;
   }
  }
  const kind=source[f.type]();
  if(dev)rows.forEach(row=>checkRow(kind,row,kernel));
  chart[f.send](layer[f.set](source,rows));
  api[f.changed]('full');
 };
 api.update=(row:Host,historical=false)=>{
  const kind=source[f.type]();
  if(dev)checkRow(kind,row,kernel);
  chart[f.send](layer[f.update](source,row,historical));
  api[f.changed]('update');
 };
 api.pop=(count=1)=>{
  const [removed,update]=layer[f.pop](source,count);
  if(removed.length){
   chart[f.send](update);
   api[f.changed]('update');
  }
  return removed.map(project);
 };
 return project;
}
