import type {CustomData,CustomSeriesOptions,IChartApi,ICustomSeriesPaneView,ISeriesApi,SeriesDefinition,SeriesPartialOptions,Time,WhitespaceData} from 'lightweight-charts';
import {linePainter,type LineFrame} from './indicatorLine';

type Host=Record<string,any>;
type Kind='candle'|'histogram'|'line'|'custom';
type State={id:number;refresh():void};
type Window={from:number;to:number};
type Slot={time:number;x:number;originalData:Host;barColor:string};
export type PaneKernel={
 memory:WebAssembly.Memory;
 series_buffer(id:number,count:number):number;
 series_pane_window(id:number,left:number,right:number,kind:number):number;
 pane_line_controls(id:number,start:number,count:number,reset:boolean):number;
 pane_line_hit(id:number,x:number,y:number,spacing:number,width:number,marker:number,tolerance:number,lineType:number):number;
 series_line_price(high:number,low:number,close:number,merged:boolean):number;
 pane_hit_slots(id:number,count:number):number;
 pane_hit_candidates(id:number,x:number,spacing:number,tolerance:number):number;
 pane_range_distance(id:number,x:number,y:number,spacing:number,tolerance:number):number;
};
export const candleSources=new WeakSet<object>();
const views=new WeakMap<object,{view:Host;kind:Kind}>();
export function customDefinition(view:Host){
 const definition={type:'Custom',isBuiltIn:false,defaultOptions:view.defaultOptions()};
 views.set(definition,{kind:'custom',view});
 return definition;
}
export function addMarketSeries<Data extends CustomData<Time>,Options extends CustomSeriesOptions>(
 chart:IChartApi,kind:'candle'|'histogram',view:ICustomSeriesPaneView<Time,Data,Options>,options:SeriesPartialOptions<Options>,pane:number
){
 const definition:SeriesDefinition<'Custom'>={type:'Custom',isBuiltIn:false,defaultOptions:view.defaultOptions()};
 views.set(definition,{kind,view});
 return chart.addSeries(definition,options,pane) as unknown as ISeriesApi<'Custom',Time,Data|WhitespaceData<Time>,Options>;
}

// A single pane factory serves V2 sources and compatible external definitions.
const development={
 factory:'_internal_createPaneView',update:'_internal_update',
 renderer:'_internal_renderer',draw:'_internal_draw',hit:'_internal_hitTest',priority:'_internal_priority',
 distance:'_internal_distance',kind:'_internal_itemType',visible:'_internal_visible',options:'_internal_options',
 time:'_internal_timeScale',scale:'_internal_priceScale',empty:'_internal_isEmpty',range:'_internal_visibleStrictRange',
 left:'_internal_left',right:'_internal_right',first:'_internal_firstValue',priceToY:'_internal_priceToCoordinate',
 factor:'_internal_conflationFactor',spacing:'_internal_barSpacing',rows:'_internal_rows',bars:'_internal_conflatedBars',
 value:'_internal_value',index:'_internal_index',merged:'_internal_originalDataCount',data:'_internal_data',
 colorer:'_internal_barColorer',style:'_internal_barStyle',color:'_internal_barColor',line:'_internal_lineColor',
 projectX:'_internal_indexesToCoordinates',projectY:'_internal_pointsArrayToCoordinates',
 slot:'_internal_time',price:'_internal_price',x:'_internal_x',y:'_internal_y',
 values:'_internal_priceValueBuilder',space:'_internal_isWhitespace',reducer:'_internal_conflationReducer',
};
const production:typeof development={
 factory:'mb',update:'Pt',renderer:'Tt',draw:'st',hit:'Qs',priority:'se',distance:'ne',kind:'ee',
 visible:'It',options:'N',time:'Et',scale:'Ft',empty:'Zi',range:'Ee',left:'Na',right:'bi',first:'Lt',priceToY:'Nt',
 factor:'sd',spacing:'ml',rows:'Bh',bars:'Ua',value:'Wt',index:'$n',merged:'Gr',data:'ue',colorer:'Sa',style:'Sh',
 color:'sh',line:'vt',projectX:'Ic',projectY:'Jo',slot:'wt',price:'Mt',x:'_t',y:'ut',values:'Ha',space:'dl',reducer:'ga',
};

export function paneDefinition(module:WebAssembly.Module,kernel:PaneKernel,dev:boolean,registered:(source:Host)=>State|undefined){
 const f=dev?development:production;
 const painter=linePainter(module);
 return (definition:Host)=>{
  const market=views.get(definition);
  const view=market?.view;
  const kind=definition.type==='Line'?'line':market?.kind;
  if(!kind)return definition;
  return {...definition,[f.factory]:(source:Host,model:Host)=>{
   if(kind==='candle')candleSources.add(source);
   const line=kind==='line';
   const custom=view?.renderer();
   let dirty=true,reset=true,valid=false,previousFactor=-1,seriesId=0,slotPtr=0;
   let slots:Slot[]=[],range:Window={from:0,to:0},spacing=0,frame:LineFrame;
   const priceToY=(price:number)=>{
    const base=source[f.first]();
    return base===null?null:source[f.scale]()[f.priceToY](price,base[f.value]);
   };
   function prepare(){
    if(!source[f.visible]())return false;
    const time=model[f.time](),factor=time[f.factor]();
    if(!dirty&&factor===previousFactor)return valid;
    if(factor!==previousFactor)reset=true;
    previousFactor=factor;dirty=false;valid=false;
    const scale=source[f.scale](),state=registered(source);
    if(!state||time[f.empty]()||scale[f.empty]())return false;
    const visible=time[f.range](),first=source[f.first]();
    if(!visible||first===null)return false;
    const rows:Host[]=source[f.bars]()[f.rows]();
    let id=state.id;
    if(time[f.options]().enableConflation&&factor>1){
     // Conflated data has a different timeline. ID zero is scratch space,
     // consumed synchronously before any renderer callbacks run.
     id=0;
     const ptr=kernel.series_buffer(id,rows.length);
     const input=new Float64Array(kernel.memory.buffer,ptr,rows.length*5);
     for(let i=0;i<rows.length;i++)input[i*5]=rows[i][f.index];
    }else state.refresh();
    const ptr=kernel.series_pane_window(id,visible[f.left](),visible[f.right](),line?2:kind==='histogram'?1:0);
    if(!ptr)return false;
    const [start,end,from,to]=new Uint32Array(kernel.memory.buffer,ptr,4);
    if(start>=end)return false;
    range={from,to};spacing=time[f.spacing]();
    const options=source[f.options](),colors=source[f.colorer]();
    const points:Host[]=[];
    for(let i=start;i<end;i++){
     const row=rows[i],index=row[f.index],values=row[f.value];
     points.push({[f.slot]:index,[f.x]:NaN,[f.y]:NaN,
      [f.price]:line?kernel.series_line_price(values[1],values[2],values[3],row[f.merged]>1):0,
      color:colors[f.style](index)[line?f.line:f.color],originalData:row[f.data]});
    }
    time[f.projectX](points);
    if(line){
     scale[f.projectY](points,first[f.value]);
     frame={range,style:options,spacing,items:points.map(p=>({x:p[f.x],y:p[f.y],color:p.color}))};
    }else{
     slots=points.map(p=>({time:p[f.slot],x:p[f.x],barColor:p.color,originalData:p.originalData}));
     view!.update({bars:slots,barSpacing:spacing,visibleRange:range,conflationFactor:factor},options);
    }
    seriesId=state.id;
    slotPtr=kernel.pane_hit_slots(seriesId,to-from);
    const positions=new Float64Array(kernel.memory.buffer,slotPtr,(to-from)*4);
    for(let i=from;i<to;i++){
     const offset=(i-from)*4;
     positions[offset]=points[i][f.slot];
     positions[offset+1]=points[i][f.x];
     positions[offset+2]=points[i][f.y];
    }
    if(line){
     const controls=kernel.pane_line_controls(seriesId,start,rows.length,reset);
     reset=false;
     if(options.lineType===2&&controls){
      const [x1,y1,x2,y2]=new Float64Array(kernel.memory.buffer,controls,4);
      frame.items.unshift({x:x1,y:y1,color:''});
      frame.items.push({x:x2,y:y2,color:''});
      frame.range={from:from+1,to:to+1};
     }
    }
    valid=true;
    return true;
   }
   const renderer={
    [f.draw](target:Host,hovered:boolean,hit:unknown){
     if(!line){custom.draw(target,priceToY,hovered,hit);return}
     target.useBitmapCoordinateSpace((scope:Parameters<typeof painter.paint>[0])=>painter.paint(scope,frame));
    },
   };
   const instance:Host={
    [f.update](reason?:string){dirty=true;if(reason==='data')reset=true},
    [f.renderer](){return prepare()?renderer:null},
    [f.hit](x:number,y:number){
     if(!prepare())return null;
     if(line){
      const style=frame.style;
      const ptr=kernel.pane_line_hit(seriesId,x,y,spacing,style.lineVisible?style.lineWidth:1,
        painter.markerSize(style),style.hitTestTolerance,style.lineType);
      if(!ptr)return null;
      const [distance,priority]=new Float64Array(kernel.memory.buffer,ptr,2);
      return {[f.priority]:priority,[f.distance]:distance,[f.kind]:priority===2?'series-point':'series-line'};
     }
     const distance=barDistance(kernel,seriesId,slotPtr,slots,range,x,y,spacing,source[f.options]().hitTestTolerance,view!,priceToY);
     return Number.isFinite(distance)?{[f.priority]:0,[f.distance]:distance,[f.kind]:'custom'}:null;
    },
   };
   if(!line){
    instance[f.values]=(row:Host)=>view!.priceValueBuilder(row);
    instance[f.space]=(row:Host)=>view!.isWhitespace(row);
    instance[f.reducer]=view!.conflationReducer;
   }
   return instance;
  }};
 };
}

function barDistance(kernel:PaneKernel,id:number,ptr:number,slots:Slot[],range:Window,x:number,y:number,spacing:number,tolerance:number,
 view:Host,project:(price:number)=>number|null){
 const count=range.to-range.from;
 if(!count)return Infinity;
 const positions=kernel.pane_hit_candidates(id,x,spacing,tolerance);
 const [from,to]=new Uint32Array(kernel.memory.buffer,positions,2);
 for(let i=from;i<to;i++){
  const values:number[]=view.priceValueBuilder(slots[range.from+i].originalData);
  const projected=values.map(project).filter((n):n is number=>n!==null);
  const pair=new Float64Array(kernel.memory.buffer,ptr+i*32+16,2);
  pair[0]=projected.length?Math.min(...projected):NaN;
  pair[1]=projected.length?Math.max(...projected):NaN;
 }
 return kernel.pane_range_distance(id,x,y,spacing,tolerance);
}
