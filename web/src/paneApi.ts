import type {plotGeometry} from './plotGeometry';

type Host = Record<string,any>;
const development = {
  widget:'_private__chartWidget', pane:'_private__pane', getter:'_private__seriesApiGetter', chart:'_internal__chartApi',
  cache:'_private__panes', api:'_private__getPaneApi', seriesApi:'_private__mapSeriesToApi', model:'_internal_model',
  index:'_internal_getPaneIndex', height:'_internal_height', resize:'_internal_changePanesHeight',
  stretch:'_internal_stretchFactor', setStretch:'_internal_setStretchFactor', full:'_internal_fullUpdate',
  widgets:'_internal_paneWidgets', move:'_internal_movePane', series:'_internal_series', element:'_internal_getElement',
  attach:'_internal_attachPrimitive',detach:'_internal_detachPrimitive', scale:'_internal_priceScaleById',
  preserve:'_internal_preserveEmptyPane', setPreserve:'_internal_setPreserveEmptyPane',
};
const production:typeof development = {
  widget:'hv',pane:'yt',getter:'jg',chart:'qg',cache:'dd',api:'bb',seriesApi:'Sb',model:'Qt',index:'_f',
  height:'$t',resize:'Ld',stretch:'F_',setStretch:'W_',full:'ka',widgets:'lv',move:'Od',series:'Y_',
  element:'fv',attach:'ol',detach:'_l',scale:'O_',preserve:'q_',setPreserve:'j_',
};

export function installPaneApi(chart:Host,kernel:ReturnType<typeof plotGeometry>,dev:boolean,
                               priceScale:(widget:Host,id:string,pane:number)=>unknown) {
  const f=dev?development:production;
  class PaneApi {
    [key:string]:any;
    constructor(pane:Host) {
      this[f.widget]=chart[f.widget];
      this[f.pane]=pane;
      this[f.getter]=(series:Host)=>chart[f.seriesApi](series);
      this[f.chart]=chart;
    }
    getHeight(){return this[f.pane][f.height]()}
    setHeight(height:number){
      const model=this[f.widget][f.model]();
      model[f.resize](model[f.index](this[f.pane]),height);
    }
    getStretchFactor(){return this[f.pane][f.stretch]()}
    setStretchFactor(value:number){
      this[f.pane][f.setStretch](value);
      this[f.widget][f.model]()[f.full]();
    }
    paneIndex(){return this[f.widget][f.model]()[f.index](this[f.pane])}
    moveTo(target:number){
      const current=this.paneIndex();
      if(current===target)return;
      if(!(target>=0 && kernel.pane_edit(1,this[f.widget][f.widgets]().length,target,target)>0)){
        throw Error('Assertion failed: Invalid pane index');
      }
      this[f.widget][f.model]()[f.move](current,target);
    }
    getSeries(){return this[f.pane][f.series]().map((source:Host)=>this[f.getter](source))??[]}
    getHTMLElement(){
      const widgets=this[f.widget][f.widgets]();
      if(!widgets || !widgets.length || !widgets[this.paneIndex()])return null;
      return widgets[this.paneIndex()][f.element]();
    }
    attachPrimitive(primitive:Host){
      this[f.pane][f.attach](primitive);
      if(primitive.attached)primitive.attached({chart:this[f.chart],requestUpdate:()=>this[f.pane][f.model]()[f.full]()});
    }
    detachPrimitive(primitive:Host){this[f.pane][f.detach](primitive)}
    priceScale(id:string){
      if(this[f.pane][f.scale](id)===null)throw Error(`Cannot find price scale with id: ${id}`);
      return priceScale(this[f.widget],id,this.paneIndex());
    }
    setPreserveEmptyPane(value:boolean){this[f.pane][f.setPreserve](value)}
    preserveEmptyPane(){return this[f.pane][f.preserve]()}
    addCustomSeries(view:Host,options:Host={},index=0){return this[f.chart].addCustomSeries(view,options,index)}
    addSeries(definition:Host,options:Host={}){return this[f.chart].addSeries(definition,options,this.paneIndex())}
  }
  chart[f.api]=(pane:Host)=>{
    let api=chart[f.cache].get(pane);
    if(!api){api=new PaneApi(pane);chart[f.cache].set(pane,api)}
    return api;
  };
}
