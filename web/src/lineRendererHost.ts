import {LineSeries,version} from 'lightweight-charts';

type Scope={context:CanvasRenderingContext2D;horizontalPixelRatio:number;verticalPixelRatio:number};
type Range={from:number;to:number};
type Item=Record<string,number|string>;
type Fields=typeof development;
type Frame=Record<string,number|Range|Item[]|undefined>;
type Renderer=Record<string,unknown>;
type Factory=(...args:unknown[])=>Record<string,Renderer>;

// The pinned host exposes line-series hit tests and crosshair semantics only
// on its built-in series. Retain the original pane view and install Rust
// geometry for its bitmap painter and hit test on the V2 instance. V1 reference series still use the stock painter.
const development={
 hit:'_internal__hitTestImpl',distance:'_internal_distance',priority:'_internal_priority',itemType:'_internal_itemType',
 factory:'_internal_createPaneView',renderer:'_internal__renderer',draw:'_internal__drawImpl',data:'_internal__data',
 items:'_internal_items',range:'_internal_visibleRange',spacing:'_internal_barWidth',width:'_internal_lineWidth',
 style:'_internal_lineStyle',type:'_internal_lineType',radius:'_internal_pointMarkersRadius',
 x:'_internal_x',y:'_internal_y',color:'_internal_lineColor'
};
const production:Fields={
 hit:'Bg',distance:'ne',priority:'se',itemType:'ee',
 factory:'mb',renderer:'Vg',draw:'et',data:'rt',items:'ot',range:'lt',spacing:'Cb',
 width:'ct',style:'Gt',type:'yb',radius:'Pb',x:'_t',y:'ut',color:'vt'
};

export type LineHit={distance:number;point:boolean};
export function rustLineDefinition(paint:(scope:Scope,frame:Frame,fields:Fields)=>void,
 pick:(x:number,y:number,frame:Frame,fields:Fields)=>LineHit|null){
 const fields=development.factory in LineSeries?development:production;
 const host=LineSeries as unknown as Record<string,Factory>;
 const factory=host[fields.factory];
 if(version()!=='5.2.1'||typeof factory!=='function')throw Error('Unsupported line renderer host '+version());
 return {...LineSeries,[fields.factory]:(...args:unknown[])=>{
  const view=factory(...args),renderer=view[fields.renderer];
  if(typeof renderer?.[fields.draw]!=='function')throw Error('Unsupported line renderer layout');
  renderer[fields.draw]=(scope:Scope)=>{
   const frame=renderer[fields.data] as Frame|null;
   if(frame)paint(scope,frame,fields);
  };
  if(typeof view[fields.hit]!=='function')throw Error('Unsupported line hit-test layout');
  Object.assign(view,{[fields.hit]:(x:number,y:number)=>{
   const frame=renderer[fields.data] as Frame|null;
   const hit=frame&&pick(x,y,frame,fields);
   return hit?{[fields.distance]:hit.distance,[fields.priority]:hit.point?2:1,[fields.itemType]:hit.point?'series-point':'series-line'}:null;
  }});
  return view;
 }};
}
