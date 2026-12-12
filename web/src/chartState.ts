import type {ChartOptions,DeepPartial,IHorzScaleBehavior,Time} from 'lightweight-charts';
import {chartDelegate} from './chartListeners';
import {chartColors} from './chartColors';
import {initialSurface,normalize} from './chartContainer';
import {installChartModel} from './chartModel';
import {mergeChartOptions} from './chartOptions';
import type {plotGeometry} from './plotGeometry';

type Host=Record<string,any>;
type Kernel=ReturnType<typeof plotGeometry>;

function defaults(kernel:Kernel,patch:DeepPartial<ChartOptions>):ChartOptions{
 const bytes=new Uint8Array(kernel.memory.buffer,kernel.chart_defaults(),kernel.chart_defaults_size());
 const {chart,price,grid,cursor}=JSON.parse(new TextDecoder().decode(bytes));
 chart.localization.locale=navigator.language;
 chart.grid={vertLines:{...grid},horzLines:{...grid}};
 chart.crosshair={vertLine:{...cursor},horzLine:{...cursor},mode:1,doNotSnapToHiddenSeriesIndices:false};
 for(const side of ['leftPriceScale','rightPriceScale','overlayPriceScales']){
  chart[side]={...price,scaleMargins:{...price.scaleMargins},visible:side==='rightPriceScale'};
 }
 const copied:Host={};
 mergeChartOptions(copied,patch);
 mergeChartOptions(chart,normalize(copied));
 return chart;
}

// V2 owns the state from the first frame. Short field names are kept for
// existing chart extensions that use the production interface.
export function chartState(parent:HTMLElement,axis:IHorzScaleBehavior<Time>,patch:DeepPartial<ChartOptions>,kernel:Kernel,dev:boolean){
 const slot=(name:string,min:string)=>dev?'_private__'+name:min;
 const key=(name:string,min:string)=>dev?'_internal_'+name:min;
 const settings=defaults(kernel,patch),options=slot('options','yn'),time=settings.timeScale;
 const {width,height}=initialSurface(kernel,parent,settings);
 axis.setOptions(settings);
 const channel=()=>chartDelegate(kernel,dev);
 const model:Host={
  [options]:settings,[slot('width','k_')]:0,[slot('panes','dd')]:[],[slot('serieses','fd')]:[],
  [slot('visibleSerieses','pd')]:null,[slot('hoveredSource','vd')]:null,
  [slot('priceScalesOptionsChanged','md')]:channel(),[slot('crosshairMoved','wd')]:channel(),
  [slot('colorParser','Io')]:chartColors(kernel,dev,settings.layout.colorParsers),
 };
 const scale:Host=model[slot('timeScale','ia')]={
  [options]:time,[slot('model','sn')]:model,[slot('horzScaleBehavior','Pu')]:axis,
  [slot('localizationOptions','Do')]:settings.localization,[slot('width','k_')]:0,
  [slot('points','Yu')]:[],[slot('baseIndexOrNull','qu')]:null,
  [slot('scrollStartPoint','Po')]:null,[slot('scaleStartPoint','yo')]:null,
  [slot('commonTransitionStartState','nc')]:null,[slot('optionsApplied','tc')]:channel(),
  [slot('timeMarksCache','sc')]:null,[slot('indicesWithData','ec')]:new Map(),
  [slot('indicesWithDataUpdateId','rc')]:-1,[slot('labels','hc')]:[],
  [slot('barSpacing','oc')]:time.barSpacing,[slot('rightOffset','lc')]:time.rightOffset,
 };
 if(time.rightOffsetPixels!==undefined)scale[slot('rightOffset','lc')]=time.rightOffsetPixels/time.barSpacing;
 installChartModel(model,kernel,dev);
 const background=model[slot('getBackgroundColor','yd')];
 model[slot('backgroundTopColor','Cd')]=background(0);
 model[slot('backgroundBottomColor','Pd')]=background(1);
 const panes:Host[]=[];
 const host:Host={
  [slot('model','sn')]:model,[key('model','Qt')]:()=>model,[options]:settings,
  [slot('width','k_')]:width,[slot('height','oo')]:height,[slot('paneWidgets','nM')]:panes,
  [key('paneWidgets','lv')]:()=>panes,[slot('paneSeparators','sM')]:[],
  [slot('invalidateMask','aM')]:null,[slot('drawPlanned','lM')]:false,[slot('drawRafId','eM')]:0,
  [slot('tableElement','uM')]:document.createElement('table'),
 };
 return host;
}
