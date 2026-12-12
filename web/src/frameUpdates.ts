import type {plotGeometry} from './plotGeometry';

type Host=Record<string,any>;
const development={
  handler:'_private__invalidateHandler',pending:'_private__invalidateMask',draw:'_private__drawImpl',
  level:'_private__globalLevel',panes:'_private__invalidatedPanes',times:'_private__timeScaleInvalidations',
  merge:'_internal_merge',paneLevel:'_internal_level',auto:'_internal_autoScale',kind:'_internal_type',value:'_internal_value',
  sync:'_private__updateGui',autoScale:'_private__applyMomentaryAutoScale',timeScale:'_private__applyTimeScaleInvalidations',
  timeAxis:'_private__timeAxisWidget',update:'_internal_update',widgets:'_private__paneWidgets',
  priceAxes:'_internal_updatePriceAxisWidgets',paint:'_internal_paint',
  planned:'_private__drawPlanned',raf:'_private__drawRafId',opts:'_private__options',
  scale:'_internal_timeScale',modelPanes:'_internal_panes',paneAuto:'_internal_momentaryAutoScale',
  fit:'_internal_fitContent',range:'_internal_setLogicalRange',spacing:'_internal_setBarSpacing',
  offset:'_internal_setRightOffset',reset:'_internal_restoreDefault',animate:'_internal_setTimeScaleAnimation',
  finished:'_internal_finished',position:'_internal_getPosition',scroll:'_internal_scrollToOffsetAnimated',source:'_private__rightOffset',
};
const production:typeof development={
  handler:'gd',pending:'aM',draw:'yM',level:'ss',panes:'ts',times:'ns',merge:'Ss',paneLevel:'rs',auto:'hs',kind:'ds',value:'Wt',
  sync:'OM',autoScale:'NM',timeScale:'FM',timeAxis:'vM',update:'Pt',widgets:'nM',priceAxes:'hw',paint:'Rm',
  planned:'lM',raf:'eM',opts:'yn',scale:'Et',modelPanes:'Gn',paneAuto:'lu',fit:'td',range:'nd',spacing:'Ms',
  offset:'gs',reset:'Wc',animate:'ps',finished:'Kc',position:'Gc',scroll:'Yc',source:'lc',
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
    this[f.level]=kernel.frame_pane_level(this[f.level],incoming[f.level]);
    incoming[f.panes].forEach((pane:Host,i:number)=>notify.call(this,i,pane));
  }
  function notify(this:Host,index:number,pane:Host){
    const panes:Map<number,Host>=this[f.panes],old=panes.get(index);
    panes.set(index,old?{
      [f.paneLevel]:kernel.frame_pane_level(old[f.paneLevel],pane[f.paneLevel]),
      [f.auto]:old[f.auto]||pane[f.auto],
    }:pane);
  }
  const dirty=dev?'_internal_invalidatePane':'es',invalidate=dev?'_private__invalidate':'kd';
  const paneFrame=dev?'_private__paneInvalidationMask':'Nd',sourceFrame=dev?'_private__invalidationMaskForSource':'Td';
  class Frame {
    [key:string]:any;
    constructor(level:number){
      this[f.panes]=new Map();
      this[f.level]=level;
      this[f.times]=[];
      this[f.merge]=merge;
      this[dirty]=notify;
    }
  }
  model[paneFrame]=(pane:Host|null,level:number)=>{
    const frame=new Frame(level);
    if(pane!==null)frame[dirty](model[f.modelPanes]().indexOf(pane),{[f.paneLevel]:level});
    return frame;
  };
  model[sourceFrame]=(source:Host,level=2)=>model[paneFrame](model[dev?'_internal_paneForSource':'Ks'](source),level);
  model[dev?'_internal_updateSource':'Ta']=(source:Host)=>model[invalidate](model[sourceFrame](source));
  const updates=dev?['_internal_cursorUpdate','_internal_lightUpdate','_internal_fullUpdate']:['Ya','mr','ka'];
  updates.forEach((name,i)=>{model[name]=()=>model[invalidate](new Frame(i+1))});
  const requests=[f.fit,dev?'_internal_setTargetLogicalRange':'sf',f.spacing,f.offset,
    dev?'_internal_resetTimeScale':'ws',f.animate,dev?'_internal_stopTimeScaleAnimation':'cs'];
  requests.forEach((name,kind)=>{
    model[name]=(value?:unknown)=>{
      const spec=kernel.chart_frame_request(kind),frame=new Frame(spec&15);
      if(spec&32)frame[f.times].push({[f.kind]:6});
      frame[f.times].push(spec&16?{[f.kind]:kind,[f.value]:value}:{[f.kind]:kind});
      model[invalidate](frame);
    };
  });
  function resumeAnimation(mask:Host,time:number){
    const queue:Host[]=mask[f.times];
    if(!queue.length)return;
    let start=0;
    while(start<queue.length){
      const ptr=kernel.frame_queue_buffer(queue.length);
      const kinds=new Uint32Array(kernel.memory.buffer,ptr,queue.length);
      for(let i=start;i<queue.length;i++)kinds[i]=queue[i][f.kind];
      const index=kernel.frame_next_animation(start);
      if(index<0)return;
      const motion=queue[index][f.value];
      if(!motion[f.finished](time)){model[f.animate](motion);return}
      // A finished callback can redraw another chart or append to this queue.
      start=index+1;
    }
  }
  // Grid marks are read from the current frame, so no per-pane view cache needs invalidation.
  model[dev?'_private__invalidate':'kd']=(mask:Host)=>model[f.handler]?.(mask);
  model[f.handler]=(mask:Host)=>{
    mask[f.merge]=merge;
    const action=kernel.frame_enqueue(host[f.pending]!==null,Boolean(host[f.planned]));
    if(action&1)host[f.pending][f.merge](mask);
    else host[f.pending]=mask;
    if(action&2){
      host[f.planned]=true;
      host[f.raf]=window.requestAnimationFrame(time=>{
        host[f.planned]=false;
        host[f.raf]=0;
        const current=host[f.pending];
        if(current!==null){
          host[f.pending]=null;
          host[f.draw](current,time);
          resumeAnimation(current,time);
        }
      });
    }
  };
  host[f.autoScale]=(mask:Host)=>{
    const panes=model[f.modelPanes]();
    for(let i=0;i<panes.length;i++){
      if(mask[f.panes].get(i)?.[f.auto])panes[i][f.paneAuto]();
    }
  };
  host[f.timeScale]=(mask:Host,time:number)=>{
    for(const op of mask[f.times]){
      const scale=model[f.scale](),value=op[f.value];
      switch(op[f.kind]){
        case 0:scale[f.fit]();break;
        case 1:scale[f.range](value);break;
        case 2:scale[f.spacing](value);break;
        case 3:scale[f.offset](value);break;
        case 4:scale[f.reset]();break;
        case 5:if(!value[f.finished](time))scale[f.offset](value[f.position](time));break;
      }
    }
  };
  host[f.paint]=(mask?:Host)=>{
    const panes=host[f.widgets],level=mask?.[f.level]??3;
    for(let i=0;i<panes.length;i++){
      panes[i][f.paint](kernel.frame_pane_level(level,mask?.[f.panes].get(i)?.[f.paneLevel]??0));
    }
    if(host[f.opts].timeScale.visible)host[f.timeAxis][f.paint](level);
  };
  const scale=model[f.scale]();
  scale[f.scroll]=(offset:number,duration=400)=>{
    if(!isFinite(offset))throw new RangeError('offset is required and must be finite number');
    if(!isFinite(duration)||duration<=0)throw new RangeError('animationDuration (optional) must be finite positive number');
    const source=scale[f.source],start=performance.now();
    const progress=(time:number)=>kernel.frame_scroll_progress(time,start,duration);
    model[f.animate]({
      [f.finished]:(time:number)=>progress(time)>=1,
      [f.position]:(time:number)=>{
        const fraction=progress(time);
        // The public JS API returns the caller's original value at completion.
        return fraction>=1?offset:kernel.frame_scroll_offset(fraction,source,offset);
      },
    });
  };
  // The detached canvas may already have scheduled its first frame. Transfer
  // that work before it can run against the new queue and options handlers.
  if(host[f.pending]){
    const initial=host[f.pending],frame=new Frame(initial[f.level]);
    frame[f.panes]=initial[f.panes];
    frame[f.times]=initial[f.times];
    if(host[f.raf])cancelAnimationFrame(host[f.raf]);
    host[f.raf]=0;host[f.planned]=false;host[f.pending]=null;
    model[f.handler](frame);
  }
  host[f.sync]=()=>host[dev?'_private__syncGuiWithModel':'MM']();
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
