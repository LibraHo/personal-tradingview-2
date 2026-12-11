import {installAutoScale} from './priceAutoScale';
import {installPriceGestures} from './priceScaleGesture';
import {installPriceCoordinates} from './priceCoordinates';
import {plotGeometry} from './plotGeometry';

type Kernel=ReturnType<typeof plotGeometry>;
type Host=Record<string,unknown>;
type Tick=Record<string,number|string>;
type Project=(value:number,first:number,keepFloat:boolean)=>number;
type Update=(first:number,span:number,high:number,low:number,minY:number,maxY:number)=>void;
const development={
 left:'_private__leftPriceScale',right:'_private__rightPriceScale',create:'_private__createPriceScale',
 builder:'_private__markBuilder',span:'_internal_tickSpan',update:'_private__updateMarks',
 marks:'_private__marks',base:'_private__base',height:'_internal_height',markHeight:'_private__tickMarkHeight',
 atY:'_private__coordinateToLogicalFunc',edges:'_private__applyEdgeMarks',project:'_private__logicalToCoordinateFunc',format:'_internal_formatLogical',log:'_internal_isLog',
 y:'_internal_coord',label:'_internal_label',value:'_internal_logical'
};
const production:typeof development={
 left:'B_',right:'A_',create:'E_',builder:'Vo',span:'Ul',update:'Zl',marks:'$l',base:'Fl',height:'$t',
 markHeight:'Yl',atY:'jl',edges:'io',project:'ql',format:'ro',log:'ho',y:'Vl',label:'eo',value:'no'
};

// Install on each scale, including overlay scales created after chart startup.
// The host replaces its mark builder synchronously when the tick size, source,
// locale or scale mode changes. The replacement needs the same Rust hooks
// before it computes its initial marks.
export function installPriceTicks(pane:object,kernel:Kernel,dev:boolean) {
 const f=dev?development:production;
 const host=pane as Host;
 function attach(scale:Host) {
  installPriceGestures(scale,kernel,dev);
  installAutoScale(scale,kernel,dev);
  const coordinates=installPriceCoordinates(scale,kernel,dev);
  function prepare(builder:Host) {
   builder[f.atY]=coordinates.atY;
   builder[f.project]=coordinates.logicalY;
   if(typeof builder[f.span]!=='function'||typeof builder[f.update]!=='function')throw Error('Unsupported price tick host');
   const markHeight=()=>Number((builder[f.markHeight] as ()=>number).call(builder));
   const span=(high:number,low:number)=>{
    if(high<low)throw Error('high < low');
    const height=(scale[f.height] as ()=>number).call(scale);
    const range=high-low;
    const magnitude=Math.pow(10,Math.max(0,Math.ceil(Math.log10(range))));
    const tick=kernel.price_tick_span(Number(builder[f.base]),magnitude,range*markHeight()/height);
    if(Number.isNaN(tick)&&Number.isFinite(range))throw Error('unexpected base');
    return tick;
   };
   builder[f.span]=span;
   const update:Update=(first,initial,high,low,minY,maxY)=>{
    const marks=builder[f.marks] as Tick[];
    const project=builder[f.project] as Project;
    const isLog=(scale[f.log] as ()=>boolean).call(scale);
    let count=0;
    kernel.price_ticks_begin(high,low,initial,minY,maxY,markHeight());
    try {
     for(let price=kernel.price_tick_value();Number.isFinite(price);price=kernel.price_tick_value()){
      const y=project(price,first,true);
      let nextSpan=Number.NaN;
      if(kernel.price_tick_accept(y)){
       const mark=marks[count]??(marks[count]={});
       mark[f.y]=y;
       mark[f.label]=(scale[f.format] as (value:number)=>string).call(scale,price);
       mark[f.value]=price;
       count++;
       if(isLog)nextSpan=span(price,low);
      }
      kernel.price_tick_advance(nextSpan);
     }
     marks.length=count;
    }finally{kernel.price_ticks_end()}
   };
   builder[f.update]=update;
   builder[f.edges]=(first:number,spacing:number,minY:number,maxY:number,minPad:number,maxPad:number)=>{
    const atY=builder[f.atY] as (y:number,base:number)=>number;
    const project=builder[f.project] as Project;
    const boundary=(y:number,from:number,to:number):Tick=>{
     const a=atY(y+from,first),b=atY(y+to,first);
     const value=kernel.boundary_price(atY(y+(from+to)/2,first),span(Math.max(a,b),Math.min(a,b)));
     return {[f.value]:value,[f.y]:project(value,first,true),[f.label]:(scale[f.format] as (value:number)=>string).call(scale,value)};
    };
    const marks=builder[f.marks] as Tick[];
    const top=boundary(minY,minPad,maxPad),bottom=boundary(maxY,-maxPad,-minPad);
    const spanPx=project(0,first,true)-project(spacing,first,true);
    const collisions=kernel.price_edge_collisions(Number(marks[0]?.[f.y]),Number(marks.at(-1)?.[f.y]),Number(top[f.y]),Number(bottom[f.y]),spanPx);
    if(collisions&1)marks.shift();
    if(collisions&2)marks.pop();
    marks.unshift(top);
    marks.push(bottom);
   };
   return builder;
  }
  let builder=prepare(scale[f.builder] as Host);
  Object.defineProperty(scale,f.builder,{
   enumerable:true,configurable:true,get:()=>builder,set:(next:Host)=>{builder=prepare(next)}
  });
  return scale;
 }
 attach(host[f.left] as Host);
 attach(host[f.right] as Host);
 const create=host[f.create] as (id:string,options:object)=>Host;
 host[f.create]=(id:string,options:object)=>attach(create.call(host,id,options));
}
