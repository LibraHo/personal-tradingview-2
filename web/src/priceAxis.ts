import {installSeriesLayout} from './priceSeriesLayout';
import {installAutoScale} from './priceAutoScale';
import {installPriceGestures} from './priceScaleGesture';
import {installPriceCoordinates} from './priceCoordinates';
import {plotGeometry} from './plotGeometry';
import {axisFormatter} from './chartFormatters';
import {installAxisFormatting} from './priceFormattingHost';

type Kernel=ReturnType<typeof plotGeometry>;
type Host=Record<string,unknown>;
type Tick=Record<string,number|string>;
type Project=(value:number,first:number,keepFloat:boolean)=>number;
type Update=(first:number,span:number,high:number,low:number,minY:number,maxY:number)=>void;
const sharedFormats=new WeakMap<Kernel,{absolute:ReturnType<typeof axisFormatter>;percentage:ReturnType<typeof axisFormatter>}>();
const development={
 refresh:'_internal_updateFormatter',cache:'_private__marksCache',source:'_private__formatterSource',sources:'_private__dataSources',
 order:'_internal_zorder',sourceBase:'_internal_base',sourceFormat:'_internal_formatter',axisFormat:'_private__formatter',
 options:'_internal_options',first:'_internal_firstValue',font:'_internal_fontSize',visibleEdges:'_internal_hasVisibleEdgeMarks',
 padding:'_internal_getEdgeMarksPadding',range:'_internal_priceRange',min:'_internal_minValue',max:'_internal_maxValue',
 rebuild:'_internal_rebuildTickMarks',getMarks:'_internal_marks',formatBatch:'_internal_formatLogicalTickmarks',
 left:'_private__leftPriceScale',right:'_private__rightPriceScale',create:'_private__createPriceScale',
 builder:'_private__markBuilder',span:'_internal_tickSpan',update:'_private__updateMarks',
 marks:'_private__marks',base:'_private__base',height:'_internal_height',markHeight:'_private__tickMarkHeight',
 atY:'_private__coordinateToLogicalFunc',edges:'_private__applyEdgeMarks',project:'_private__logicalToCoordinateFunc',format:'_internal_formatLogical',log:'_internal_isLog',
 y:'_internal_coord',label:'_internal_label',value:'_internal_logical'
};
const production:typeof development={
 refresh:'vl',cache:'Co',source:'So',sources:'bo',order:'ln',sourceBase:'Kh',sourceFormat:'sl',axisFormat:'el',
 options:'N',first:'Lt',font:'P',visibleEdges:'Xl',padding:'Ql',range:'ar',min:'Je',max:'Qe',rebuild:'Kl',getMarks:'zl',formatBatch:'so',
 left:'B_',right:'A_',create:'E_',builder:'Vo',span:'Ul',update:'Zl',marks:'$l',base:'Fl',height:'$t',
 markHeight:'Yl',atY:'jl',edges:'io',project:'ql',format:'ro',log:'ho',y:'Vl',label:'eo',value:'no'
};

// Every scale has its own builder and marks, including overlay scales created
// after startup. Canvas, locale callbacks and log conversion stay in the host.
export function installPriceTicks(pane:object,kernel:Kernel,dev:boolean) {
 const f=dev?development:production;
 const host=pane as Host;
 let formats=sharedFormats.get(kernel);
 if(!formats){
  formats={absolute:axisFormatter(false,kernel),percentage:axisFormatter(true,kernel)};
  sharedFormats.set(kernel,formats);
 }
 const {absolute,percentage}=formats;
 function attach(scale:Host) {
  installAxisFormatting(scale,kernel,percentage,dev);
  installPriceGestures(scale,kernel,dev);
  installSeriesLayout(scale,kernel,dev);
  installAutoScale(scale,kernel,dev);
  const coordinates=installPriceCoordinates(scale,kernel,dev);
  const numeric=(field:string)=>(scale[field] as ()=>number).call(scale);
  const options=()=>(scale[f.options] as ()=>{mode:number;entireTextOnly:boolean;tickMarkDensity:number}).call(scale);
  function createBuilder(base:number,initial:Tick[]=[]) {
   const builder:Host={[f.base]:base,[f.marks]:initial,[f.atY]:coordinates.atY,[f.project]:coordinates.logicalY};
   const markHeight=()=>Math.ceil(numeric(f.font)*options().tickMarkDensity);
   builder[f.markHeight]=markHeight;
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
   builder[f.getMarks]=()=>builder[f.marks];
   builder[f.rebuild]=()=>{
    const first=(scale[f.first] as ()=>number|null).call(scale);
    if(first===null){builder[f.marks]=[];return}
    const height=numeric(f.height);
    const atY=builder[f.atY] as (y:number,base:number)=>number;
    const bottom=atY(height-1,first),top=atY(0,first);
    const inset=options().entireTextOnly?numeric(f.font)/2:0;
    const [high,low,minY,maxY]=new Float64Array(kernel.memory.buffer,kernel.price_tick_layout(bottom,top,height,inset),4);
    if(high===low){builder[f.marks]=[];return}
    const spacing=span(high,low);
    update(first,spacing,high,low,minY,maxY);
    if(numeric(f.visibleEdges)){
     const range=(scale[f.range] as ()=>Record<string,()=>number>).call(scale);
     let min=range[f.min](),max=range[f.max]();
     if(numeric(f.log)){min=coordinates.fromLog(min);max=coordinates.fromLog(max)}
     if(kernel.price_tick_edges(spacing,low,high,min,max)){
      const padding=numeric(f.padding);
      (builder[f.edges] as (...args:number[])=>void)(first,spacing,minY,maxY,padding,padding*2);
     }
    }
    const marks=builder[f.marks] as Tick[];
    const labels=(scale[f.formatBatch] as (prices:number[])=>string[]).call(scale,marks.map(m=>Number(m[f.value])));
    // A custom formatter can synchronously rebuild this same axis.
    const current=builder[f.marks] as Tick[];
    for(let i=0;i<current.length;i++)current[i][f.label]=labels[i];
   };
   return builder;
  }
  const initial=scale[f.builder] as Host;
  scale[f.builder]=createBuilder(Number(initial[f.base]),initial[f.marks] as Tick[]);
  scale[f.refresh]=()=>{
   scale[f.cache]=null;
   const sources=scale[f.sources] as Record<string,()=>number>[];
   // Read getters before writing shared WASM scratch. A getter may re-enter another axis.
   const ranks=sources.map(source=>Number(source[f.order]()));
   const ptr=kernel.format_source_ranks(ranks.length);
   new Float64Array(kernel.memory.buffer,ptr,ranks.length).set(ranks);
   const index=kernel.format_source_index();
   const selected=index===-1?null:sources[index];
   scale[f.source]=selected;
   const sourceBase=selected===null?100:selected[f.sourceBase]();
   const mode=options().mode;
   scale[f.axisFormat]=mode===2?percentage:mode===3?axisFormatter(false,kernel):selected===null?absolute:selected[f.sourceFormat]();
   const builder=createBuilder(kernel.format_axis_base(mode,sourceBase));
   scale[f.builder]=builder;
   (builder[f.rebuild] as ()=>void)();
  };
  return scale;
 }
 attach(host[f.left] as Host);
 attach(host[f.right] as Host);
 const create=host[f.create] as (id:string,options:object)=>Host;
 host[f.create]=(id:string,options:object)=>attach(create.call(host,id,options));
}
