import type {plotGeometry} from './plotGeometry';

type Host = Record<string, any>;

const development = {
  sources:'_private__dataSources', ordered:'_internal_orderedSources', render:'_internal_orderedSourcesForRendering',
  invalidate:'_private__invalidateSourceCaches', setOrder:'_internal_setSeriesOrder', rank:'_internal_zorder',
  setRank:'_internal_setZorder', options:'_internal_options', left:'_private__leftPriceScale', right:'_private__rightPriceScale',
  scale:'_internal_priceScale', axisSources:'_internal_dataSources', preferred:'_internal_defaultPriceScale',
  visible:'_internal_defaultVisiblePriceScale', hovered:'_internal_hoveredSource', owner:'_internal_source',
  clearAxis:'_internal_invalidateSourcesCache', formatter:'_internal_updateFormatter', redraw:'_internal_lightUpdate',
};
const production:typeof development = {
  sources:'bo', ordered:'Dt', render:'_u', invalidate:'Z_', setOrder:'vu', rank:'ln',
  setRank:'_n', options:'N', left:'B_', right:'A_', scale:'Ft', axisSources:'kl', preferred:'kn',
  visible:'Zs', hovered:'cu', owner:'uu', clearAxis:'a_', formatter:'vl', redraw:'mr',
};

export function orderedSources(sources:Host[],kernel:ReturnType<typeof plotGeometry>,dev:boolean):Host[]{
  const f=dev?development:production;
  const snapshot=sources.slice();
  if(snapshot.length<2)return snapshot;
  const ranks=snapshot.map(source=>{
    const rank=source[f.rank]();
    if(rank===null)throw Error('Value is null');
    return rank;
  });
  const ptr=kernel.pane_source_ranks(ranks.length);
  new Float64Array(kernel.memory.buffer,ptr,ranks.length).set(ranks);
  const offset=kernel.pane_source_order();
  const indices=new Uint32Array(kernel.memory.buffer,offset,ranks.length);
  return Array.from(indices,i=>snapshot[i]);
}

export function bindPaneSources(model:Host,kernel:ReturnType<typeof plotGeometry>,dev:boolean) {
  const f=dev?development:production;
  return (pane:Host,id:number)=>{
    const sources:Host[]=pane[f.sources];
    const isSeries=(source:Host)=>typeof source[dev?'_internal_seriesType':'bh']==='function';
    pane[dev?'_internal_series':'Y_']=()=>sources.filter(isSeries);
    pane[dev?'_internal_orderedSeries':'Vt']=()=>pane[f.ordered]().filter(isSeries);
    let ordered:Host[]|undefined;
    let render:{base:Host[];hovered:Host|undefined;enabled:boolean;rows:Host[]}|undefined;
    pane[f.invalidate]=()=>{ordered=undefined;render=undefined};
    pane[f.ordered]=()=>{
      if(ordered)return ordered;
      ordered=orderedSources(sources,kernel,dev);
      return ordered;
    };
    pane[f.render]=()=>{
      const base:Host[]=pane[f.ordered]();
      const hovered=model[f.hovered]()?.[f.owner],enabled=model[f.options]().hoveredSeriesOnTop;
      if(render&&render.base===base&&render.hovered===hovered&&render.enabled===enabled)return render.rows;
      const index=enabled?base.indexOf(hovered):-1;
      let rows=base;
      if(kernel.pane_hover_to_top(base.length,index,enabled)){
        rows=base.slice();
        rows.push(...rows.splice(index,1));
      }
      render={base,hovered,enabled,rows};
      return rows;
    };
    pane[f.setOrder]=(source:Host,order:number)=>{
      const index=sources.indexOf(source);
      if(index===-1)throw Error('Assertion failed: setSeriesOrder: invalid data source');
      const destination=kernel.pane_axis_reorder(id,index,order);
      sources.splice(index,1);
      sources.splice(destination,0,source);
      sources.forEach((row,i)=>row[f.setRank](i));
      pane[f.invalidate]();
      for(const axis of [pane[f.left],pane[f.right]]){
        axis[f.clearAxis]();
        axis[f.formatter]();
      }
      model[f.redraw]();
    };
    function axis(visibleOnly:boolean):Host|null{
      const leftFirst=model[f.options]().defaultVisiblePriceScaleId==='left';
      const a=pane[leftFirst?f.left:f.right],b=pane[leftFirst?f.right:f.left];
      const primary=Boolean(a[f.options]().visible),secondary=Boolean(b[f.options]().visible);
      const populated=(scale:Host,visible:boolean)=>!visibleOnly&&visible&&scale[f.axisSources]().length>0;
      let choice=kernel.pane_price_axis(visibleOnly,primary,secondary,populated(a,primary),populated(b,secondary),sources.length>0);
      if(choice===2){
        const sourceScale=sources[0][f.scale]();
        if(sourceScale!==null)return sourceScale;
        choice=kernel.pane_price_axis(false,primary,secondary,false,false,false);
      }
      return choice===0?a:choice===1?b:null;
    }
    pane[f.preferred]=()=>axis(false);
    pane[f.visible]=()=>axis(true);
  };
}
