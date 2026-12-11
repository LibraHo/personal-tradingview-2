// Map the timeline's indices onto the pane without reading a rounded visible range.
type AxisKernel={
 memory:WebAssembly.Memory;
 bar_x(width:number,spacing:number,right:number,index:number):number;
 float_index_at_x(width:number,spacing:number,right:number,x:number):number;
 index_buffer(count:number):number;
 project_indices(width:number,spacing:number,right:number):void;
};
const development={
 width:'_private__width',spacing:'_private__barSpacing',offset:'_private__rightOffset',
 base:'_internal_baseIndex',empty:'_internal_isEmpty',toX:'_internal_indexToCoordinate',
 fromX:'_private__coordinateToFloatIndex',batch:'_internal_indexesToCoordinates',
 time:'_internal_time',x:'_internal_x'
};
const production:typeof development={
 width:'k_',spacing:'oc',offset:'lc',base:'Dc',empty:'Zi',toX:'jt',fromX:'Bc',batch:'Ic',time:'wt',x:'_t'
};

export function installTimeCoordinates(scale:Record<string,unknown>,engine:AxisKernel,dev:boolean){
 const f=dev?development:production;
 const width=()=>Number(scale[f.width]),spacing=()=>Number(scale[f.spacing]);
 const right=()=>(scale[f.base] as ()=>number).call(scale)+Number(scale[f.offset]);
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
