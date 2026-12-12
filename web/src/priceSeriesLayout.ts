import type {plotGeometry} from './plotGeometry';
import {logPrice} from './priceCoordinates';

type Host=Record<string,unknown>;
type Row=Record<string,number>;
type Window={from:number;to:number};
const development={
 height:'_internal_height',currentHeight:'_private__height',setHeight:'_internal_setHeight',
 top:'_private__topMarginPx',bottom:'_private__bottomMarginPx',above:'_private__marginAbove',below:'_private__marginBelow',
 inner:'_internal_internalHeight',cache:'_private__internalHeightCache',clear:'_private__invalidateInternalHeightCache',
 marks:'_private__marksCache',inverted:'_internal_isInverted',options:'_private__options',
 valid:'_private__makeSureItIsValid',range:'_internal_priceRange',low:'_internal_minValue',high:'_internal_maxValue',
 points:'_internal_pointsArrayToCoordinates',bars:'_internal_barPricesToCoordinates',price:'_internal_price',y:'_internal_y',
 fields:['_internal_open','_internal_high','_internal_low','_internal_close'],
 outputs:['_internal_openY','_internal_highY','_internal_lowY','_internal_closeY'],
 log:'_private__logFormula',digits:'_internal_logicalOffset',offset:'_internal_coordOffset',
};
const production:typeof development={
 height:'$t',currentHeight:'oo',setHeight:'$o',top:'qo',bottom:'Yo',above:'vo',below:'mo',inner:'jo',cache:'_o',clear:'Lo',marks:'Co',
 inverted:'Fo',options:'yn',valid:'Ko',range:'ar',low:'Je',high:'Qe',points:'Jo',bars:'t_',price:'Mt',y:'ut',
 fields:['jr','qr','Yr','Kr'],outputs:['i_','n_','s_','e_'],log:'ko',digits:'Ol',offset:'Nl',
};

export function installSeriesLayout(scale:Host,kernel:ReturnType<typeof plotGeometry>,dev:boolean){
 const f=dev?development:production;
 const call=<T>(name:string)=>(scale[name] as ()=>T).call(scale);
 const options=()=>scale[f.options] as {mode:number;scaleMargins:{top:number;bottom:number}};
 const margin=(upper:boolean)=>{
  const above=upper!==Boolean(call(f.inverted));
  const share=options().scaleMargins[above?'top':'bottom'];
  return kernel.axis_margin(call(f.height),share,scale[above?f.above:f.below] as number);
 };
 scale[f.top]=()=>margin(true);
 scale[f.bottom]=()=>margin(false);
 scale[f.clear]=()=>{scale[f.cache]=null};
 scale[f.setHeight]=(height:number)=>{
  if(height===scale[f.currentHeight])return;
  scale[f.currentHeight]=height;
  call(f.clear);
  scale[f.marks]=null;
 };
 scale[f.inner]=()=>scale[f.cache]||(scale[f.cache]=kernel.axis_drawable_height(call(f.height),call(f.top),call(f.bottom)));

 function project(rows:Row[],base:number,window:Window|undefined,ohlc:boolean){
  call(f.valid);
  const bottom=call<number>(f.bottom),range=call<Record<string,()=>number>|null>(f.range);
  if(range===null)throw Error('Value is null');
  const low=range[f.low](),high=range[f.high](),inner=call<number>(f.inner),inverted=call<boolean>(f.inverted);
  const start=window===undefined?0:window.from,end=window===undefined?rows.length:window.to;
  if(!(start<end))return;
  const mode=options().mode,formula=scale[f.log] as Row;
  const input=ohlc?f.fields:[f.price],output=ohlc?f.outputs:[f.y];
  const count=Math.ceil(end-start)*input.length;
  const ptr=kernel.axis_value_buffer(count);
  const values=new Float64Array(kernel.memory.buffer,ptr,count);
  for(let i=start,k=0;i<end;i++){
   const row=rows[i];
   for(const field of input){
    const v=row[field];
    values[k++]=mode===1?logPrice(v,formula[f.digits],formula[f.offset],false):v;
   }
  }
  kernel.axis_project_values(base,mode,low,high,inner,bottom,scale[f.currentHeight] as number,inverted);
  for(let i=start,k=0;i<end;i++){
   const row=rows[i];
   if(!ohlc&&isNaN(row[f.price])){k++;continue}
   for(const field of output)row[field]=values[k++];
  }
 }
 scale[f.points]=(rows:Row[],base:number,window?:Window)=>project(rows,base,window,false);
 scale[f.bars]=(rows:Row[],base:number,window?:Window)=>project(rows,base,window,true);
}
