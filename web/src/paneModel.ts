import {paneFactory} from './paneState';
import type {plotGeometry} from './plotGeometry';

type Host=Record<string,any>;
const development={
 panes:'_private__panes',allSeries:'_private__serieses',scale:'_private__timeScale',options:'_private__options',
 prune:'_private__cleanupIfPaneIsEmpty',get:'_private__getOrCreatePane',add:'_private__addPane',
 attach:'_private__addSeriesToPane',find:'_internal_paneForSource',index:'_internal_getPaneIndex',
 seriesPane:'_private__seriesPaneIndex',remove:'_internal_removePane',swap:'_internal_swapPanes',move:'_internal_movePane',
 mask:'_private__paneInvalidationMask',invalidate:'_private__invalidate',notifyPane:'_internal_invalidatePane',
 level:'_internal_level',auto:'_internal_autoScale',preserve:'_internal_preserveEmptyPane',sources:'_internal_dataSources',
 ordered:'_internal_orderedSources',series:'_internal_series',full:'_internal_fullUpdate',light:'_internal_lightUpdate',
 side:'_internal_defaultVisiblePriceScaleId',settings:'_internal_options',addSource:'_internal_addDataSource',
 removeSource:'_internal_removeDataSource',apply:'_internal_applyOptions',destroy:'_internal_destroy',
 clearVisible:'_internal_invalidateVisibleSeries',reindex:'_internal_recalculateIndicesWithData',
 addSeries:'_internal_addSeriesToPane',removeSeries:'_internal_removeSeries',moveSeries:'_internal_moveSeriesToPane',
 moveScale:'_internal_moveSeriesToScale',
};
const production:typeof development={
 panes:'dd',allSeries:'fd',scale:'ia',options:'yn',prune:'nf',get:'xd',add:'cf',attach:'tf',find:'Ks',index:'_f',
 seriesPane:'hf',remove:'Ad',swap:'zd',move:'Od',mask:'Nd',invalidate:'kd',notifyPane:'es',level:'rs',auto:'hs',
 preserve:'q_',sources:'kl',ordered:'Dt',series:'Y_',full:'ka',light:'mr',side:'ef',settings:'N',addSource:'h_',
 removeSource:'l_',apply:'vr',destroy:'m',clearVisible:'Pa',reindex:'dc',addSeries:'Qd',removeSeries:'if',moveSeries:'rf',moveScale:'ya',
};
export function installPaneModel(model:Host,kernel:ReturnType<typeof plotGeometry>,dev:boolean){
 const f=dev?development:production;
 const panes=model[f.panes] as Host[],series=model[f.allSeries] as Host[];
 const createPane=paneFactory(model,model[f.scale],kernel,dev);
 panes.forEach(pane=>createPane(pane));
 const required=(p:Host|null)=>{if(p===null)throw Error('Value is null');return p};
 function drop(index:number){
  const [pane]=panes.splice(index,1);
  const cursor=model[dev?'_internal_crosshairSource':'Vd']();
  if(cursor[dev?'_internal_pane':'Kn']()===pane)model[dev?'_internal_clearCurrentPosition':'Zd']();
  pane[f.destroy]();
 }
 function edit(op:number,from:number,to=0){
  switch(kernel.pane_edit(op,panes.length,from,to)){
   case -1:throw Error('Assertion failed: Invalid pane index');
   case 0:return;
   case 1:drop(from);break;
   case 2:[panes[from],panes[to]]=[panes[to],panes[from]];break;
   case 3:{const [pane]=panes.splice(from,1);panes.splice(to,0,pane);break}
  }
  model[f.full]();
 }
 model[f.remove]=(index:number)=>edit(0,index);
 model[f.swap]=(first:number,second:number)=>edit(1,first,second);
 model[f.move]=(from:number,to:number)=>edit(2,from,to);
 model[f.index]=(pane:Host)=>panes.indexOf(pane);
 model[f.find]=(source:Host)=>panes.includes(source)?source:panes.find(p=>p[f.ordered]().includes(source))??null;
 model[f.seriesPane]=(s:Host)=>panes.findIndex(p=>p[f.series]().includes(s));
 model[f.add]=(index?:number)=>{
  const pane=createPane();
  panes.push(pane);
  const mask=model[f.mask](null,3);
  mask[f.notifyPane](index??panes.length-1,{[f.level]:0,[f.auto]:true});
  model[f.invalidate](mask);return pane;
 };
 model[f.get]=(requested:number)=>{
  const index=kernel.pane_target(requested,panes.length);
  if(index<0)throw Error('Assertion failed: Index should be greater or equal to 0');
  return index===panes.length?model[f.add](index):panes[index];
 };
 model[f.prune]=(pane:Host)=>{
  if(pane[f.preserve]()||!kernel.pane_prune(false,pane[f.sources]().length,panes.length))return false;
  const index=model[f.index](pane);
  if(index<0)return false;
  drop(index);model[f.full]();return true;
 };
 model[f.side]=()=>{
  const options=model[f.options],preferred=options.defaultVisiblePriceScaleId;
  const result=kernel.pane_default_scale(options.leftPriceScale.visible,options.rightPriceScale.visible);
  return result<0?preferred:result===0?'left':'right';
 };
 model[f.attach]=(s:Host,pane:Host)=>{
  const requested=s[f.settings]().priceScaleId;
  const scale=requested===undefined?model[f.side]():requested;
  pane[f.addSource](s,scale);
  if(scale!=='left'&&scale!=='right')s[f.apply](s[f.settings]());
 };
 function change(operation:number,s:Host,index=0,id=''){
  let action=0,answer=false,previous:Host|null=null,target:Host;
  while((action=kernel.pane_series_next(operation,action,answer))!==0){
   answer=false;
   switch(action){
    case 1:target=model[f.get](index);break;
    case 2:model[f.attach](s,target!);break;
    case 3:series.push(s);break;
    case 4:model[f.clearVisible]();answer=series.length===1;break;
    case 5:model[f.full]();break;
    case 6:model[f.light]();break;
    case 7:previous=model[f.find](s);break;
    case 8:{
     const at=series.indexOf(s);
     if(at===-1)throw Error('Assertion failed: Series not found');
     required(previous);series.splice(at,1);break;
    }
    case 9:required(previous)[f.removeSource](s);break;
    case 10:if(s[f.destroy])s[f.destroy]();break;
    case 11:model[f.scale][f.reindex]();break;
    case 12:answer=model[f.prune](previous);break;
    case 13:
     if(kernel.pane_target(index,panes.length)<0)throw Error('Assertion failed: Index should be greater or equal to 0');
     answer=index===model[f.seriesPane](s);break;
    case 14:answer=required(previous)[f.sources]().length===0;break;
    case 15:required(previous)[f.removeSource](s,true);break;
    case 16:required(previous)[f.addSource](s,id,true);break;
   }
  }
 }
 model[f.addSeries]=(s:Host,index:number)=>change(0,s,index);
 model[f.removeSeries]=(s:Host)=>change(1,s);
 model[f.moveSeries]=(s:Host,index:number)=>change(2,s,index);
 model[f.moveScale]=(s:Host,id:string)=>change(3,s,0,id);
}
