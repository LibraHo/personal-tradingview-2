import {installPriceAxisPainter} from './priceAxisPainter';
import type {IChartApi} from 'lightweight-charts';
import type {plotGeometry} from './plotGeometry';

type Host = Record<string,unknown>;
type AxisView = Record<string,(options?:unknown,secondLine?:boolean)=>number>;
type Fix = (views:AxisView[],options:unknown,center:number)=>void;
const development={
 widget:'_private__chartWidget',paint:'_internal_paint',panes:'_internal_paneWidgets',
 left:'_internal_leftPriceAxisWidget',right:'_internal_rightPriceAxisWidget',fix:'_private__fixLabelOverlap',
 size:'_private__size',coordinate:'_internal_coordinate',render:'_internal_getRenderCoordinate',
 height:'_internal_height',set:'_internal_setRenderCoordinate',
};
const production:typeof development={
 widget:'hv',paint:'Rm',panes:'lv',left:'yw',right:'Pw',fix:'Om',size:'nm',
 coordinate:'Ei',render:'Hi',height:'$t',set:'Ui',
};

export function installPriceLabelLayout(chart:IChartApi,kernel:ReturnType<typeof plotGeometry>,dev:boolean) {
 const f=dev?development:production;
 const host=(chart as unknown as Host)[f.widget] as Host;
 const paint=host[f.paint] as (mask:unknown)=>void;
 const attached=new WeakSet<Host>();
 if(typeof paint!=='function')throw Error('Unsupported chart paint host');
 function attach(axis:Host|null){
  if(!axis||attached.has(axis))return;
  if(typeof axis[f.fix]!=='function')throw Error('Unsupported price label host');
  const align:Fix=(views,options,center)=>{
   const size=axis[f.size] as {height:number}|null;
   if(!size||!views.length)return;
   const ptr=kernel.axis_labels(views.length);
   const input=new Float64Array(kernel.memory.buffer,ptr,views.length*4);
   views.forEach((v,i)=>{
    input[i*4]=v[f.coordinate]();
    input[i*4+1]=v[f.height](options,false);
    input[i*4+2]=v[f.height](options,true);
    input[i*4+3]=v[f.render]();
   });
   kernel.align_price_labels(center,size.height);
   const output=new Float64Array(kernel.memory.buffer,ptr,views.length*4);
   views.forEach((v,i)=>{
    const y=output[i*4+3];
    if(y!==v[f.render]())v[f.set](y);
   });
  };
  installPriceAxisPainter(axis,kernel,dev);
  axis[f.fix]=align;
  attached.add(axis);
 }
 // Newly visible axes and new panes are allocated before their first paint.
 host[f.paint]=(mask:unknown)=>{
  const panes=(host[f.panes] as ()=>Record<string,()=>Host|null>[]).call(host);
  for(const pane of panes){attach(pane[f.left]());attach(pane[f.right]())}
  paint.call(host,mask);
 };
}
