// Map the timeline's indices onto the pane without reading a rounded visible range.
import {installTimeWindow,type WindowEngine} from './timeWindow';
import {installTimeScaleModel,type TimeModelKernel} from './timeScaleModel';
type AxisKernel=WindowEngine & TimeModelKernel & {
 memory:WebAssembly.Memory;
 bar_x(width:number,spacing:number,right:number,index:number):number;
 float_index_at_x(width:number,spacing:number,right:number,x:number):number;
 time_spacing_limit(width:number,count:number,bound:number,lower:boolean,fixed:boolean):number;
 time_offset_limit(width:number,spacing:number,count:number,base:number,lower:boolean,fixed:boolean):number;
 time_scroll_offset(start:number,x:number,spacing:number,offset:number):number;
 time_axis_drag_spacing(width:number,start:number,x:number,original:number):number;
 index_buffer(count:number):number;
 project_indices(width:number,spacing:number,right:number):void;
};
const development={
 width:'_private__width',spacing:'_private__barSpacing',offset:'_private__rightOffset',
 base:'_internal_baseIndex',empty:'_internal_isEmpty',toX:'_internal_indexToCoordinate',
 fromX:'_private__coordinateToFloatIndex',batch:'_internal_indexesToCoordinates',
 time:'_internal_time',x:'_internal_x',options:'_private__options',points:'_private__points',
 baseOrNull:'_private__baseIndexOrNull',minSpace:'_private__minBarSpacing',maxSpace:'_private__maxBarSpacing',
 minOffset:'_private__minRightOffset',maxOffset:'_private__maxRightOffset',scroll:'_internal_scrollTo',
 scale:'_internal_scaleTo',scrollStart:'_private__scrollStartPoint',scaleStart:'_private__scaleStartPoint',
 state:'_private__commonTransitionStartState',savedSpace:'_internal_barSpacing',savedOffset:'_internal_rightOffset',
 adjust:'_private__correctOffset',invalid:'_private__visibleRangeInvalidated',setSpace:'_internal_setBarSpacing'
};
const production:typeof development={
 width:'k_',spacing:'oc',offset:'lc',base:'Dc',empty:'Zi',toX:'jt',fromX:'Bc',batch:'Ic',time:'wt',x:'_t',
 options:'yn',points:'Yu',baseOrNull:'qu',minSpace:'ad',maxSpace:'ld',minOffset:'od',maxOffset:'_d',
 scroll:'p_',scale:'c_',scrollStart:'Po',scaleStart:'yo',state:'nc',savedSpace:'ml',savedOffset:'Oc',
 adjust:'Rc',invalid:'Xu',setSpace:'Ms'
};

export function installTimeCoordinates(scale:Record<string,unknown>,engine:AxisKernel,dev:boolean){
 const f=dev?development:production;
 installTimeWindow(scale,engine,dev);
 installTimeScaleModel(scale,engine,dev);
 const width=()=>Number(scale[f.width]),spacing=()=>Number(scale[f.spacing]);
 const right=()=>(scale[f.base] as ()=>number).call(scale)+Number(scale[f.offset]);
 const count=()=>(scale[f.points] as unknown[]).length;
 const options=()=>scale[f.options] as {minBarSpacing:number;maxBarSpacing:number;fixLeftEdge:boolean;fixRightEdge:boolean};
 scale[f.minSpace]=()=>{
  const o=options();
  return engine.time_spacing_limit(width(),count(),o.minBarSpacing,true,o.fixLeftEdge&&o.fixRightEdge);
 };
 scale[f.maxSpace]=()=>engine.time_spacing_limit(width(),count(),options().maxBarSpacing,false,false);
 scale[f.minOffset]=()=>count()===0||scale[f.baseOrNull]===null?null:
  engine.time_offset_limit(width(),spacing(),count(),Number(scale[f.baseOrNull]),true,options().fixLeftEdge);
 scale[f.maxOffset]=()=>engine.time_offset_limit(width(),spacing(),count(),0,false,options().fixRightEdge);
 scale[f.scroll]=(x:number)=>{
  const start=scale[f.scrollStart];
  if(start===null)return;
  const state=scale[f.state] as Record<string,number>;
  scale[f.offset]=engine.time_scroll_offset(Number(start),x,spacing(),state[f.savedOffset]);
  scale[f.invalid]=true;
  (scale[f.adjust] as ()=>void).call(scale);
 };
 scale[f.scale]=(x:number)=>{
  const state=scale[f.state] as Record<string,number>|null;
  if(!state)return;
  const value=engine.time_axis_drag_spacing(width(),Number(scale[f.scaleStart]),x,state[f.savedSpace]);
  if(!Number.isNaN(value))(scale[f.setSpace] as (s:number)=>void).call(scale,value);
 };
 scale[f.toX]=(index:number)=>(scale[f.empty] as ()=>boolean).call(scale)||!Number.isInteger(index)?
  0:engine.bar_x(width(),spacing(),right(),index);
 scale[f.fromX]=(x:number)=>engine.float_index_at_x(width(),spacing(),right(),x);
 scale[f.batch]=(points:Record<string,number>[],visible?:{from:number;to:number})=>{
  const from=visible?.from??0,to=visible?.to??points.length;
  if(to<=from)return;
  const pointer=engine.index_buffer(to-from);
  const buffer=new Float64Array(engine.memory.buffer,pointer,to-from);
  for(let i=from;i<to;i++)buffer[i-from]=points[i][f.time];
  engine.project_indices(width(),spacing(),right());
  for(let i=from;i<to;i++)points[i][f.x]=buffer[i-from];
 };
}
