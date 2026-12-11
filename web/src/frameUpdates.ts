import type {plotGeometry} from './plotGeometry';

type Host=Record<string,any>;
const development={
  handler:'_private__invalidateHandler',pending:'_private__invalidateMask',draw:'_private__drawImpl',
  level:'_private__globalLevel',panes:'_private__invalidatedPanes',times:'_private__timeScaleInvalidations',
  merge:'_internal_merge',paneLevel:'_internal_level',auto:'_internal_autoScale',kind:'_internal_type',value:'_internal_value',
  sync:'_private__updateGui',autoScale:'_private__applyMomentaryAutoScale',timeScale:'_private__applyTimeScaleInvalidations',
  timeAxis:'_private__timeAxisWidget',update:'_internal_update',widgets:'_private__paneWidgets',
  priceAxes:'_internal_updatePriceAxisWidgets',paint:'_internal_paint',
};
const production:typeof development={
  handler:'gd',pending:'aM',draw:'yM',level:'ss',panes:'ts',times:'ns',merge:'Ss',paneLevel:'rs',auto:'hs',kind:'ds',value:'Wt',
  sync:'OM',autoScale:'NM',timeScale:'FM',timeAxis:'vM',update:'Pt',widgets:'nM',priceAxes:'hw',paint:'Rm',
};

export function installFrameUpdates(host:Host,model:Host,kernel:ReturnType<typeof plotGeometry>,dev:boolean){
  const f=dev?development:production;
  function merge(this:Host,incoming:Host){
    const before:Host[]=this[f.times],after:Host[]=incoming[f.times];
    if(after.length){
      const items=before.concat(after);
      const ptr=kernel.frame_queue_buffer(items.length);
      const kinds=new Uint32Array(kernel.memory.buffer,ptr,items.length);
      items.forEach((item,i)=>{kinds[i]=item[f.kind]});
      const count=kernel.frame_queue_merge(before.length);
      const order=new Int32Array(kernel.memory.buffer,kernel.frame_queue_order(),count);
      this[f.times]=Array.from(order,i=>{
        if(i<0)return {[f.kind]:6};
        const item=items[i],kind=item[f.kind];
        if(i<before.length)return item;
        return kind===0||kind===4?{[f.kind]:kind}:{[f.kind]:kind,[f.value]:item[f.value]};
      });
    }
    this[f.level]=Math.max(this[f.level],incoming[f.level]);
    const panes:Map<number,Host>=this[f.panes];
    incoming[f.panes].forEach((pane:Host,i:number)=>{
      const old=panes.get(i);
      panes.set(i,old?{[f.paneLevel]:Math.max(old[f.paneLevel],pane[f.paneLevel]),[f.auto]:old[f.auto]||pane[f.auto]}:pane);
    });
  }
  const schedule=model[f.handler];
  model[f.handler]=(mask:Host)=>{mask[f.merge]=merge;schedule(mask)};
  if(host[f.pending])host[f.pending][f.merge]=merge;
  host[f.draw]=(mask:Host,time:number)=>{
    const level=mask[f.level];
    let stage=0;
    while((stage=kernel.frame_next(stage,level,stage===4&&host[f.pending]?.[f.level]===3))!==0){
      switch(stage){
        case 1:case 6:host[f.sync]();break;
        case 2:case 7:host[f.autoScale](stage===2?mask:host[f.pending]);break;
        case 3:case 8:
          host[f.timeScale](stage===3?mask:host[f.pending],time);
          if(stage===8){mask=host[f.pending];host[f.pending]=null}
          break;
        case 4:
          host[f.timeAxis][f.update]();
          host[f.widgets].forEach((pane:Host)=>pane[f.priceAxes]());
          break;
        case 5:merge.call(host[f.pending],mask);break;
        case 9:host[f.paint](mask);break;
      }
    }
  };
}
