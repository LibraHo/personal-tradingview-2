import {installChartCapture} from '../src/chartCapture';
import {createSeriesMarkers,defaultHorzScaleBehavior,createChart,customSeriesDefaultOptions,AreaSeries,BarSeries,BaselineSeries,CandlestickSeries,HistogramSeries,LineSeries} from 'lightweight-charts';
import {chartSignalMarkers as v1Signals} from './fixtures/v1SignalMarkers';
import {chartSignalMarkers} from '../src/chartSignalMarkers';
import {seriesMarkers as rustMarkers} from '../src/seriesMarkers';
import {createMarketChart,marketTimeAxis} from '../src/timeAxis';
import {plotGeometry} from '../src/plotGeometry';
import {addIndicatorPlot} from '../src/indicatorPlot';
import {addMainCandles,configureCandleAxis} from '../src/mainCandleSeries';
import {bindViewportDrag,bindViewportPinch,bindViewportWheel,createViewport,indexAtX,timeAtX} from '../src/chartViewport';
import {sessionBackground as v1Background} from './fixtures/v1SessionBackground';
import {visibleExtremeLabels as v1Extremes} from './fixtures/v1VisibleExtremes';
import {visibleExtremeLabels} from '../src/VisibleExtremes';
import {createSessionBackground} from '../src/SessionBackground';
import {measureLine as v1Measure} from './fixtures/v1MeasureLine';
import {measureLine} from '../src/MeasureLine';
import {hitTestDrawing as v1Hit} from './fixtures/v1HitTestDrawing';
import {hitTestDrawing} from '../src/drawingTools';
import * as referenceTrends from './fixtures/v1TrendExtensions';
import {trendExtension,drawingTimeCoordinate} from '../src/TrendExtensions';
import {referenceLinks} from './fixtures/v1ChartLinks';
import {createChartLinks} from '../src/chartLinks';
import {loadEngine} from '../src/rustCandleChart';

function checkTimeWeights(module) {
  const axes=[new (defaultHorzScaleBehavior())(),marketTimeAxis(module)];
  const utc=s=>Date.parse(s)/1000;
  const datasets=[
    [],[0],[-60.5,-1,-0.01,0,0.999,1,1.001,60,300,1800,3600,10800,21600,43200,86400],
    ['1900-02-28','1900-03-01','1999-12-31','2000-01-01','2000-02-29','2000-03-01','2100-03-01'],
    [{year:2024,month:12,day:31},{year:2025,month:1,day:2}],
    ['2024-03-08T21:00Z','2024-03-11T13:30Z','2024-11-01T20:00Z','2024-11-04T14:30Z'].map(utc),
  ];
  for(const times of datasets)for(let start=0;start<=times.length;start++){
    const results=axes.map(axis=>{
      const points=times.map(t=>({time:axis.convertHorzItemToInternal(t),timeWeight:17}));
      axis.fillWeightsForPoints(points,start);
      return points.map(p=>p.timeWeight);
    });
    if(String(results[0])!==String(results[1]))throw Error('time weights differ '+JSON.stringify({times,start,results}));
  }
  for(const weight of [0,10,20,21,22,30,31,32,33,50,60,70]){
    const marks=[{weight:0},{weight}];
    if(axes[0].maxTickMarkWeight(marks)!==axes[1].maxTickMarkWeight(marks))throw Error('time emphasis differs '+weight);
  }
}

function checkMarketCalendar(module){
 const axes=[new (defaultHorzScaleBehavior())(),marketTimeAxis(module)];
 let cases=0;
 function check(tag,fn){
  const values=axes.map(a=>{try{return JSON.stringify(fn(a))}catch(e){return e.name+': '+e.message}});
  if(values[0]!==values[1])throw Error('chart calendar '+tag+' '+JSON.stringify(values));
  cases++;
 }
 const times=['1900-02-28','2000-02-29','2026-11-01','2026-2-3','2026-02-30','invalid',0,-.125,1.00023,
  -8640000000000,8640000000000,8640000000001,{year:0,month:1,day:1},{year:99.7,month:2.5,day:0,stamp:123},
  {year:2024,month:-23,day:60},{year:-1,month:13,day:1},{year:2000,month:12,day:-.8}];
 for(const v of times){
  check('convert '+JSON.stringify(v),axis=>{const t=axis.convertHorzItemToInternal(v);return [axis.key(v),axis.key(t),axis.cacheKey(t)]});
  check('preprocess '+JSON.stringify(v),axis=>{const rows=[{time:v},{time:v}];axis.preprocessData(rows);return rows});
 }
 for(const v of [[],[{time:'2025-01-01'}],[{time:43.25}],[{time:{year:5,month:1,day:1}}]]){
  for(const probe of [0,'2025-01-01',{year:2026,month:2,day:31},'bad']){
   check('converter '+JSON.stringify([v,probe]),axis=>axis.key(axis.createConverterToInternalObj(v)(probe)));
  }
 }
 for(const locale of ['en-US','zh-CN','fr-FR'])for(const [timeVisible,secondsVisible] of [[false,true],[true,false],[true,true]]){
  const dateFormat="dd MMM 'yy / yyyy-MMMM-MM-dd yy 🙂",localization={locale,dateFormat};
  const options={timeScale:{timeVisible,secondsVisible},localization};
  axes.forEach(a=>a.setOptions(options));
  for(const v of times){
   check('date label '+locale+' '+JSON.stringify(v),axis=>axis.formatHorzItem(axis.convertHorzItemToInternal(v)));
  }
  for(const weight of [0,10,20,21,22,30,31,32,33,50,60,70,10.4])for(const cb of [0,1,2]){
   const original='2024-11-03',v={year:2024,month:11,day:3};
   options.timeScale.tickMarkFormatter=cb===0?undefined:(at,kind,lang)=>cb===1?null:[at,kind,lang].join('|');
   check('tick '+[locale,timeVisible,secondsVisible,weight,cb],axis=>
    axis.formatTickmark({originalTime:original,time:axis.convertHorzItemToInternal(v),weight},localization));
  }
 }
 return cases;
}

function checkCrosshairPosition(charts){
 const dev='_private__timeScale' in charts[0].timeScale();
 const f=dev?{model:'_private__model',cross:'_internal_crosshairSource',index:'_internal_appliedIndex',x:'_internal_appliedX',y:'_internal_appliedY',
  price:'_private__price',visible:'_internal_visible',ox:'_internal_originCoordX',oy:'_internal_originCoordY',save:'_internal_saveOriginCoord',erase:'_internal_clearOriginCoord',
  move:'_internal_setPosition',clear:'_internal_clearPosition',snap:'_internal_snapToVisibleSeriesIfNeeded',notify:'_internal_updateAllViews',pane:'_internal_pane',opts:'_private__options',
  scale:'_internal_defaultPriceScale',first:'_internal_firstValue',empty:'_internal_isEmpty',priceY:'_internal_priceToCoordinate',time:'_internal_timeScale',toX:'_internal_indexToCoordinate',
  visibleSeries:'_internal_visibleSerieses',bars:'_internal_bars',search:'_internal_search',row:'_internal_index'}:
  {model:'sn',cross:'Vd',index:'Bt',x:'ni',y:'si',price:'fn',visible:'It',ox:'Bn',oy:'En',save:'In',erase:'Vn',move:'An',clear:'zn',snap:'Fn',notify:'Nn',pane:'Kn',
  opts:'yn',scale:'kn',first:'Lt',empty:'Zi',priceY:'Nt',time:'Et',toX:'jt',visibleSeries:'Wn',bars:'Un',search:'Hn',row:'$n'};
 const run=chart=>{
  const model=chart.timeScale()[f.model],cursor=model[f.cross](),time=model[f.time](),log=[],trace=[];
  const notify=cursor[f.notify],project=time[f.toX],sources=model[f.visibleSeries],snapOption=cursor[f.opts].doNotSnapToHiddenSeriesIndices;
  let nonlinear=false;
  const panes=[false,true,null,0,21].map((v,i)=>({[f.scale]:()=>({[f.empty]:()=>v===true,[f.first]:()=>v===null?null:10,
    [f.priceY]:(price,anchor)=>{log.push(['y',i,price,anchor,cursor[f.index]()]);return price*2-anchor}})}));
  const stamp=n=>typeof n==='number'&&!Number.isFinite(n)?String(n):Object.is(n,-0)?'-0':n;
  const snapshot=()=>[cursor[f.index](),cursor[f.x](),cursor[f.y](),cursor[f.price],cursor[f.visible](),cursor[f.ox](),cursor[f.oy](),panes.indexOf(cursor[f.pane]())].map(stamp);
  try{
   cursor[f.notify]=()=>log.push('views');
   time[f.toX]=i=>{log.push(['x',i,cursor[f.index]()]);return nonlinear?NaN:i*7.25};
   cursor[f.clear]();cursor[f.save](123.5,-0);trace.push(snapshot());
   for(const [i,price,pane] of [[1,11,0],[1,11,0],[1,11,4],[1,0,1],[NaN,7,1],[-1,NaN,2],[3,44,3],[-0,-0,0]]){
    log.length=0;cursor[f.move](i,price,panes[pane]);trace.push([snapshot(),log.slice()]);
   }
   cursor[f.erase]();trace.push(snapshot());cursor[f.clear]();trace.push(snapshot());
   for(const enabled of [true,false])for(const pairs of [[],[[null,null]],[[2,null],[4,8]],[[null,8],[null,9]],[[2,6],[3,7]],[[2,6],[4,8]],[[4,4],[null,8]]]){
    cursor[f.opts].doNotSnapToHiddenSeriesIndices=enabled;
    model[f.visibleSeries]=()=>pairs.map(([left,right],n)=>({[f.bars]:()=>({[f.search]:(i,dir)=>{
     log.push([n,i,dir]);const candidate=dir<0?left:right;return candidate===null?null:{[f.row]:candidate};
    }})}));
    for(const t of [2,4,5,5.5,10])for(nonlinear of [false,true]){
     log.length=0;trace.push([stamp(cursor[f.snap](t)),log.slice()]);
    }
   }
   return trace;
  }finally{cursor[f.notify]=notify;time[f.toX]=project;model[f.visibleSeries]=sources;cursor[f.opts].doNotSnapToHiddenSeriesIndices=snapOption;cursor[f.clear]();}
 };
 const [old,next]=charts.map(run);
 for(let i=0;i<old.length;i++)if(JSON.stringify(old[i])!==JSON.stringify(next[i]))throw Error('crosshair state '+i+' '+JSON.stringify([old[i],next[i]]));
 return old.length;
}

function checkSeriesFormatters(charts){
 const options=[
  {type:'price',precision:0,minMove:1},{type:'price',precision:2,minMove:.01},
  {type:'price',precision:2,minMove:.05},{type:'price',precision:3,minMove:.125},
  {type:'price',precision:5,minMove:.00007},{type:'price',precision:2,minMove:5},
  {type:'price',precision:12,minMove:1e-12},{type:'percent',precision:2,minMove:.01},
  {type:'percent',precision:3,minMove:.001},{type:'volume',precision:0,minMove:1},
  {type:'volume',precision:3,minMove:.001},{type:'volume',precision:9,minMove:1e-9},
  {type:'custom',minMove:.01,formatter:v=>'unit '+v},
  {type:'custom',minMove:1,formatter:v=>'value '+v,tickmarksFormatter:vs=>vs.map(v=>'axis '+v)}];
 const prices=[0,-0,1e-20,1e-15,.00000005,.005,.05,.995,.9999,1,3.125,-3.125,42.375,
  994.999,995,999994.99,999995,999999994,999999995,2**52+1,1e21,Infinity,-Infinity,NaN];
 const series=charts.map(c=>c.addSeries(LineSeries));
 let count=0;
 try{
  for(const option of options){
   const formatter=series.map(s=>{s.applyOptions({priceFormat:option});return s.priceFormatter()});
   for(const value of [...prices,...prices.map(v=>-v)]){
    const [a,b]=formatter.map(f=>f.format(value));
    if(a!==b)throw Error('series price label '+JSON.stringify({option,value,a,b}));
    count++;
   }
   const [a,b]=formatter.map(f=>f.formatTickmarks(prices));
   if(JSON.stringify(a)!==JSON.stringify(b))throw Error('series tick labels '+JSON.stringify({option,a,b}));
   count++;
  }
 }finally{series.forEach((s,i)=>charts[i].removeSeries(s))}
 return count;
}

// Exercise the public option changes and the scale's current marks. The latter
// includes localization and edge placement even when the overlay axis is hidden.
async function checkAxisFormatters(charts) {
 const dev=Boolean(charts[0].timeScale()._private__timeScale);
 const f=dev?{source:'_internal__series',scale:'_internal_priceScale',selected:'_private__formatterSource',
  refresh:'_internal_updateFormatter',builder:'_private__markBuilder',
  base:'_private__base',marks:'_internal_marks',logical:'_internal_logical',label:'_internal_label',
  y:'_internal_coord',fmt:'_internal_formatter',rebuild:'_internal_rebuildTickMarks'}:
  {source:'ae',scale:'Ft',selected:'So',refresh:'vl',builder:'Vo',base:'Fl',marks:'zl',
   logical:'no',label:'eo',y:'Vl',fmt:'sl',rebuild:'Kl'};
 const axes=charts.map(chart=>[0,1,2].map((i)=>chart.addSeries(LineSeries,{
  priceScaleId:'contract-format',priceFormat:i===0?{type:'volume',precision:1,minMove:.125}:
   i===1?{type:'custom',minMove:.025,formatter:v=>'P '+v,tickmarksFormatter:vs=>vs.map(v=>'K '+v)}:
   {type:'price',minMove:.01,precision:2}},1)));
 let count=0;
 try{
  axes.forEach((series,j)=>{
   series.forEach((s,i)=>s.setData([-61.5,0,20,110].map((p,k)=>({time:1704067200+60*k,value:p+i}))));
   charts[j].timeScale().fitContent();
  });
  await new Promise(r=>requestAnimationFrame(r));
  for(const mode of [0,1,2,3])for(const inverted of [false,true])for(const ranks of [[0,1,2],[8,-3,1],[1,1,0],[4,4,4],[Infinity,NaN,Infinity]]){
   const samples=axes.map(list=>{
    const sources=list.map(s=>s[f.source]),scale=sources[0][f.scale]();
    list[0].applyOptions({visible:!inverted});
    list[0].priceScale().applyOptions({mode,invertScale:inverted,entireTextOnly:inverted,
     ensureEdgeTickMarksVisible:true,tickMarkDensity:1.5});
    const rank=dev?'_internal_zorder':'ln';
    const getters=sources.map(s=>s[rank]);
    try{
     sources.forEach((s,i)=>{s[rank]=()=>ranks[i]});
     scale[f.refresh]();
     const builder=scale[f.builder],fmt=scale[f.fmt]();
     builder[f.rebuild]();
     return [sources.indexOf(scale[f.selected]),builder[f.base],[0,-19.456,20340.8].map(v=>fmt.format(v)),
      builder[f.marks]().map(m=>[m[f.logical],m[f.y],m[f.label]])];
    }finally{sources.forEach((s,i)=>{s[rank]=getters[i]});scale[f.refresh]()}
   });
   if(JSON.stringify(samples[0])!==JSON.stringify(samples[1]))throw Error('scale formatter '+JSON.stringify({mode,inverted,ranks,samples}));
   count++;
  }
 }finally{axes.forEach((list,j)=>list.forEach(s=>charts[j].removeSeries(s)))}
 return count;
}

function checkScaleLabels(charts){
 const valueSets=[[0,-0,1.005,-7.125,73],[Number.NaN,-Infinity,1e-20,2**52+1,Infinity]];
 const endpoints=charts.map(chart=>chart.addSeries(LineSeries,{priceScaleId:'label-contract',
  priceFormat:{type:'custom',minMove:.01,formatter:v=>'series '+v,tickmarksFormatter:vs=>vs.map(v=>'tick '+v)}},1));
 const dev=Boolean(endpoints[0]._internal__series);
 const f=dev?{source:'_internal__series',scale:'_internal_priceScale',locale:'_private__localizationOptions',
  price:'_internal_formatPrice',logical:'_internal_formatLogical',absolute:'_internal_formatPriceAbsolute',
  pct:'_internal_formatPricePercentage',batch:'_internal_formatLogicalTickmarks'}:
  {source:'ae',scale:'Ft',locale:'Do',price:'Ji',logical:'ro',absolute:'xa',pct:'Ca',batch:'so'};
 let count=0;
 try{
  for(const mode of [0,1,2,3])for(const localize of [0,1,2,3])for(const first of [-43,-0,.125,200]){
   for(const values of valueSets){
    const samples=endpoints.map(series=>{
     series.priceScale().applyOptions({mode});
     const axis=series[f.source][f.scale](),original=axis[f.locale],log=[];
     const number=n=>Object.is(n,-0)?'-0':String(n);
     const single=tag=>(v,...rest)=>{log.push([tag,number(v),rest.length]);return tag+' '+number(v)};
     const batch=tag=>vs=>{log.push([tag,vs===values,...vs.map(number)]);return vs.map(n=>tag+' '+number(n))};
     axis[f.locale]={...original,
      priceFormatter:localize&1?single('价'):undefined,percentageFormatter:localize&1?single('幅'):undefined,
      tickmarksPriceFormatter:localize&2?batch('刻度'):undefined,tickmarksPercentageFormatter:localize&2?batch('%刻度'):undefined};
     try{
      const scalar=values.map(v=>[axis[f.price](v,first),axis[f.logical](v),axis[f.absolute](v),axis[f.pct](v,first)]);
      return [scalar,axis[f.batch](values),log];
     }finally{axis[f.locale]=original}
    });
    if(JSON.stringify(samples[0])!==JSON.stringify(samples[1]))throw Error('localized label '+JSON.stringify({mode,localize,first,samples}));
    count++;
   }
  }
 }finally{endpoints.forEach((series,j)=>charts[j].removeSeries(series))}
 return count;
}

function checkSeriesRanges(charts){
 const series=charts.map(chart=>chart.addSeries(CandlestickSeries));
 const support=charts.map(chart=>chart.addSeries(LineSeries,{},1));
 const t=i=>1704067200+i*60;
 const rows=Array.from({length:389},(_,i)=>({time:t(i),open:2+i%13,close:5+i%17,high:35+i%23,low:-3-i%5}));
 const withGaps=rows.filter((_,i)=>i%4!==1);
 const fields=series[0]._internal__series?
  {source:'_internal__series',bars:'_internal_bars',extent:'_internal_minMaxOnRangeCached',min:'_internal_min',max:'_internal_max'}:
  {source:'ae',bars:'Un',extent:'Eh',min:'Uh',max:'$h'};
 const transitions=[
  ()=>series.forEach(s=>s.setData(withGaps)),
  ()=>support.forEach(s=>s.setData(rows.map(r=>({time:r.time,value:r.open})))),
  ()=>series.forEach(s=>s.update({...rows[60],high:12345},true)),
  ()=>series.forEach(s=>s.update({...rows.at(-1),time:t(400),low:-999})),
  ()=>series.forEach(s=>s.pop(7)),
  ()=>support.forEach((s,i)=>charts[i].removeSeries(s)),
  ()=>series.forEach(s=>s.setData([]))
 ];
 try{
  let logicalRanges=0;
  for(const [step,change] of transitions.entries()){
   change();
   for(const range of [null,...[[-Infinity,Infinity],[-31,-1],[-.9,0],[-3,14.3],[0,1],[1.1,1.5],[16.5,17],[31,32],
       [31.2,31.2],[389,399.1],[399.1,410],[810,811],[8,7],[NaN,2]].map(([from,to])=>({from,to}))]){
    const capture=s=>{try{return s.barsInLogicalRange(range)}catch(e){return [e.name,e.message]}};
    const [a,b]=series.map(capture);
    if(JSON.stringify(a)!==JSON.stringify(b))throw Error('series logical bounds '+JSON.stringify({step,range,a,b}));
    logicalRanges++;
   }
   for(const at of [-20,-1,0,1,1.25,17,30,31,32,63,181,300,388,389,400,410])
    for(const mode of [-1,0,1]){
     const [a,b]=series.map(s=>s.dataByIndex(at,mode));
     if(JSON.stringify(a)!==JSON.stringify(b))throw Error('series lookup '+JSON.stringify({step,at,mode,a,b}));
    }
   for(const [start,end] of [[-33,-1],[-1,0],[-10,600],[1,1],[9,4],[12,30],[30,31],[30,60],[31,65],[60,91],[143,283],[341,388],[390,420]])
    for(const plots of [[0],[1],[2],[3],[0,2],[0,1,2,3],[]]){
     const [a,b]=series.map(s=>{
      const list=s[fields.source][fields.bars]();
      const bounds=list[fields.extent](start,end,plots);
      return bounds?[bounds[fields.min],bounds[fields.max]]:null;
     });
     if(JSON.stringify(a)!==JSON.stringify(b))throw Error('series bounds '+JSON.stringify({step,start,end,plots,a,b}));
    }
  }
  return transitions.length+logicalRanges;
 }finally{series.forEach((s,i)=>charts[i].removeSeries(s))}
}

function checkSeriesStorage(charts){
 const dev='_private__timeScale' in charts[0].timeScale();
 const f=dev?{source:'_internal__series',bars:'_internal_bars',rows:'_internal_rows',indices:'_internal_indices',
  value:'_internal_value',index:'_internal_index',set:'_internal_setData',search:'_internal_search',at:'_internal_valueAt',
  first:'_internal_firstIndex',last:'_internal_lastIndex',tail:'_internal_last',size:'_internal_size',empty:'_internal_isEmpty',
  contains:'_internal_contains',extent:'_internal_minMaxOnRangeCached',min:'_internal_min',max:'_internal_max'}:
  {source:'ae',bars:'Un',rows:'Bh',indices:'Lh',value:'Wt',index:'$n',set:'ht',search:'Hn',at:'Mh',first:'Rh',last:'Qn',
   tail:'kh',size:'Th',empty:'Zi',contains:'ze',extent:'Eh',min:'Uh',max:'$h'};
 const series=charts.map(c=>c.addSeries(LineSeries));
 function run(api){
  const list=api[f.source][f.bars](),trace=[];
  const encode=value=>value===undefined?'undefined':typeof value==='number'&&Number.isNaN(value)?'NaN':value;
  for(const keys of [[],[0],[3,5,9,31,32,60,61,97],[2,2,3],[]]){
   const rows=keys.map((k,id)=>({[f.index]:k,[f.value]:[k,k+1,k-1,k,77-id],id,custom:{label:id}}));
   list[f.set](rows);
   const indices=list[f.indices]();
   trace.push([list[f.rows]()===rows,list[f.size](),list[f.empty](),list[f.tail]()===rows.at(-1),
    list[f.first](),list[f.last](),indices.slice(),indices===list[f.indices]()]);
   for(const index of [-1,0,1,2,3,5,30,31,32,48,60,61,97,99,NaN]){
    const exact=list[f.at](index);
    trace.push([index,exact?.id,exact!==null&&exact!==rows[exact.id]&&exact.custom===rows[exact.id].custom,
     list[f.contains](index),...[-1,0,1,8].map(dir=>{try{return list[f.search](index,dir)?.id??null}catch(err){return err.name}})]);
   }
   for(const [start,end] of [[0,97],[30,65],[-1,-1],[48,49]])for(const plots of [[4],[12],[2,4],[]]){
    const result=list[f.extent](start,end,plots);
    trace.push(result?[encode(result[f.min]),encode(result[f.max])]:null);
   }
   // Snapshot membership stays at the last setData revision; boundary/row access is live.
   if(rows.length)rows[0][f.index]+=1;
   trace.push([indices.slice(),list[f.indices]()===indices,list[f.first](),list[f.rows]()[0]?.[f.index]]);
  }
  return trace;
 }
 try{
  const [reference,current]=series.map(run);
  for(let i=0;i<reference.length;i++)if(JSON.stringify(reference[i])!==JSON.stringify(current[i]))
   throw Error('series storage '+i+' '+JSON.stringify([reference[i],current[i]]));
  return reference.length;
 }finally{series.forEach((s,i)=>charts[i].removeSeries(s))}
}

async function checkTimeBounds(charts,series){
 const scales=charts.map(c=>c.timeScale()),dev=Boolean(scales[0]._private__timeScale);
 const f=dev?['_private__timeScale','_internal_startScroll','_internal_scrollTo','_internal_endScroll',
  '_internal_startScale','_internal_scaleTo','_internal_endScale']:
  ['ia','f_','p_','v_','u_','c_','d_'];
 const hosts=scales.map(s=>s[f[0]]);
 const rows=Array.from({length:83},(_,i)=>({time:1700000000+i*60,value:1+i%7}));
 const verify=(tag)=>{
  const sample=s=>[s.scrollPosition(),s.options().barSpacing,s.getVisibleLogicalRange(),s.logicalToCoordinate(0),s.coordinateToLogical(71)];
  const [before,after]=scales.map(sample);
  if(JSON.stringify(before)!==JSON.stringify(after))throw Error('time-axis edge '+tag+' '+JSON.stringify([before,after]));
 };
 let count=0;
 for(const size of [0,1,83])for(const [left,right,max] of [[false,false,0],[true,false,11],[false,true,0],[true,true,0]]){
  series.forEach(s=>s.setData(rows.slice(0,size)));
  scales.forEach(s=>s.applyOptions({fixLeftEdge:left,fixRightEdge:right,minBarSpacing:.75,maxBarSpacing:max,barSpacing:7.5}));
  await new Promise(r=>requestAnimationFrame(r));
  for(const spacing of [.01,3.125,10000]){
   scales.forEach(s=>s.applyOptions({barSpacing:spacing}));
   for(const target of [-10000,3.75,10000]){
    scales.forEach(s=>s.scrollToPosition(target,false));
    verify('scroll '+[size,left,right,max,spacing,target]);
   }
  }
  for(const [start,move,end] of [[1,2,3],[4,5,6]]){
   hosts.forEach(s=>s[f[start]](123.75));
   for(const x of [-121,0,47.125,360,1000]){
    hosts.forEach(s=>s[f[move]](x));
    verify('drag '+[size,left,right,start,x]);
   }
   hosts.forEach(s=>s[f[end]]());
  }
  count++;
 }
 scales.forEach(s=>s.applyOptions({fixLeftEdge:false,fixRightEdge:false,minBarSpacing:.5,maxBarSpacing:0}));
 return count;
}

function checkTimeScaleApi(module){
 const elements=[0,1].map(()=>document.body.appendChild(document.createElement('div')));
 const options={width:380,height:150,layout:{attributionLogo:false}};
 const charts=[createChart(elements[0],options),createMarketChart(elements[1],module,options)];
 const scales=charts.map(chart=>chart.timeScale()),series=charts.map(c=>c.addSeries(LineSeries));
 const dev='_private__timeScale' in scales[0],field=dev?'_private__timeScale':'ia';
 const rangeMethod=dev?'_internal_timeRangeForLogicalRange':'Cc';
 let checks=0;
 const normalize=n=>typeof n==='number'&&!Number.isFinite(n)?String(n):n;
 function observe(fn){try{return ['ok',fn()]}catch(error){return [error.name,error.message]}}
 function equal(label,fn){
  const results=scales.map((axis,i)=>JSON.stringify(observe(()=>fn(axis,i)),(_,v)=>normalize(v)));
  if(results[0]!==results[1])throw Error('time scale API '+label+' '+results.join(' / '));
  checks++;
 }
 try{
  for(const times of [[],[101],[101,103,107,120],['2024-02-01','2024-02-08','2024-02-29']]){
   series.forEach(s=>s.setData(times.map((time,i)=>({time,value:i+1}))));
   for(const from of [-Infinity,-8,-.5,0,.49,.5,1.5,9,Infinity,NaN]){
    for(const to of [-Infinity,-1.5,-.5,.5,1,2,3.5,8,Infinity,NaN]){
     equal('logical endpoints '+[from,to],axis=>{
      const r=axis[field][rangeMethod]({from,to});
      return [r.from.originalTime,r.to.originalTime];
     });
    }
   }
   for(const time of [99,101,102,140,'2024-02-09',{year:2024,month:2,day:8}]){
    for(const nearest of [false,true])equal('nearest',axis=>axis.timeToIndex(time,nearest));
    equal('coordinate',axis=>axis.timeToCoordinate(time));
   }
   for(const n of [-111.5,0,1,2.25,37,700]){
    equal('coordinates',axis=>[axis.coordinateToTime(n),axis.coordinateToLogical(n),axis.logicalToCoordinate(n)]);
   }
   equal('size',axis=>[axis.width(),axis.height()]);
   equal('bad viewport',axis=>axis.setVisibleLogicalRange({from:1,to:-1}));
   equal('date range',axis=>axis.setVisibleRange({from:101,to:119}));
   equal('scroll invalid',axis=>axis.scrollToPosition(Infinity,true));
   equal('option copy',axis=>{
    const saved=axis.options(),old=saved.barSpacing;
    saved.barSpacing=-99;
    return [old,axis.options().barSpacing];
   });
  }
 }finally{charts.forEach(c=>c.remove());elements.forEach(e=>e.remove())}
 return checks;
}

async function checkTimeWindow(module){
 const parents=[0,1].map(()=>document.body.appendChild(document.createElement('div')));
 const options={width:480,height:150,layout:{attributionLogo:false}};
 const charts=[createChart(parents[0],options),createMarketChart(parents[1],module,options)];
 const rows=Array.from({length:123},(_,i)=>({time:1700000000+60*i,value:12+i%3}));
 const series=charts.map(c=>c.addSeries(LineSeries)),axes=charts.map(c=>c.timeScale());
 const traces=[[],[]];
 let count=0;
 async function check(label,action){
  traces.forEach(log=>log.length=0);
  for(let i=0;i<2;i++)action(i);
  await new Promise(resolve=>requestAnimationFrame(resolve));
  const samples=axes.map((axis,i)=>[axis.getVisibleLogicalRange(),axis.getVisibleRange(),axis.scrollPosition(),
   axis.options().barSpacing,axis.logicalToCoordinate(1),traces[i]]);
  if(JSON.stringify(samples[0])!==JSON.stringify(samples[1]))throw Error('time window '+label+' '+JSON.stringify(samples));
  count++;
 }
 try{
  axes.forEach((axis,i)=>{
   axis.subscribeVisibleLogicalRangeChange(range=>traces[i].push(['logical',range]));
   axis.subscribeVisibleTimeRangeChange(range=>traces[i].push(['time',range]));
  });
  for(const fixed of [false,true])for(const lock of [false,true])for(const pixels of [0,37.125]){
   const tag=[fixed,lock,pixels].join('/');
   await check(tag+' options',i=>axes[i].applyOptions({fixLeftEdge:fixed,lockVisibleTimeRangeOnResize:lock,
    rightOffsetPixels:pixels,rightOffset:3.125,barSpacing:4.75}));
   await check(tag+' empty',i=>series[i].setData([]));
   await check(tag+' fit empty',i=>axes[i].fitContent());
   await check(tag+' data',i=>series[i].setData(rows));
   await check(tag+' fit content',i=>axes[i].fitContent());
   for(const range of [{from:-9.75,to:20.125},{from:50.25,to:50.25},{from:95.5,to:126.25}]){
    await check(tag+' set range',i=>axes[i].setVisibleLogicalRange(range));
    for(const width of [341,550,480])await check(tag+' resize '+width,i=>charts[i].resize(width,150,true));
   }
   await check(tag+' reset',i=>axes[i].resetTimeScale());
  }
 }finally{charts.forEach(c=>c.remove());parents.forEach(el=>el.remove())}
 return count;
}

function checkPriceRangeObjects(types, dev){
 const f=dev?{raw:'_internal_toRaw',from:'_internal_fromRaw',clone:'_internal_clone',equals:'_internal_equals',
  length:'_internal_length',empty:'_internal_isEmpty',merge:'_internal_merge',scale:'_internal_scaleAroundCenter',shift:'_internal_shift',
  min:'_internal_minValue',max:'_internal_maxValue'}:
  {raw:'sr',from:'er',clone:'Xe',equals:'Ze',length:'tr',empty:'Zi',merge:'Ss',scale:'ir',shift:'nr',min:'Je',max:'Qe'};
 if(types[0]===types[1])throw Error('chart axes still share the reference range constructor');
 let cases=0;
 for(const [low,high] of [[0,-0],[-1,1],[2,2],[40,10],[-Infinity,Infinity],[NaN,17],[NaN,NaN],
   [Number.MIN_VALUE,4e-320],[1e308,1.7e308]]){
  for(const amount of [0,-0,1,2,-1,.125,1e-320,Infinity,NaN,null,'2']){
   const trace=types.map((Type,index)=>{
    const range=new Type(low,high),clone=range[f.clone](),raw=clone[f.raw](),copy=Type[f.from](raw);
    const opposite=new types[1-index](high,low),joined=range[f.merge](opposite);
    const values=[range[f.length](),range[f.empty](),copy[f.equals](range),range[f.equals](null),range[f.merge](null)===range,
     range[f.equals](opposite),Type[f.from](null)===null,joined[f.min](),joined[f.max]()];
    clone[f.scale](amount);values.push(clone[f.min](),clone[f.max](),range[f.min](),range[f.max]());
    clone[f.shift](amount);return values.concat(clone[f.min](),clone[f.max](),clone[f.equals](range));
   });
   if(trace[0].some((v,i)=>!Object.is(v,trace[1][i])))throw Error('price range '+[low,high,amount]+' '+trace.join('/'));
   cases++;
  }
 }
 return cases;
}

function checkPriceModeChanges(scales,dev){
 const f=dev?{change:'_internal_setMode',mode:'_internal_mode',auto:'_internal_autoScale',invert:'_internal_isInverted',
  options:'_private__options',stored:'_private__priceRange',invalid:'_private__invalidatedForRange',valid:'_internal_isValid',
  refresh:'_internal_updateFormatter',builder:'_private__markBuilder',rebuild:'_internal_rebuildTickMarks',marks:'_private__marksCache',
  channel:'_private__modeChanged',fire:'_internal_fire',low:'_internal_minValue',high:'_internal_maxValue'}:
  {change:'Ao',mode:'_e',auto:'hs',invert:'Fo',options:'yn',stored:'rr',invalid:'co',valid:'do',refresh:'vl',builder:'Vo',
   rebuild:'Kl',marks:'Co',channel:'Mo',fire:'p',low:'Je',high:'Qe'};
 let count=0;
 for(const previous of [0,1,2,3])for(const target of [undefined,0,1,2,3]){
  for(const range of [null,[-.25,8],[-400,400],[-0,1e-17]]){
   for(const reenter of [false,true]){
    const logs=scales.map(scale=>{
     const keys=[f.options,f.stored,f.invalid,f.refresh,f.builder,f.marks,f.channel];
     const saved=keys.map(k=>Object.getOwnPropertyDescriptor(scale,k));
     const log=[];
     const Type=scale[f.stored].constructor;
     try{
      scale[f.options]={...scale[f.options],mode:previous,autoScale:false,invertScale:false};
      scale[f.stored]=range&&new Type(...range);
      scale[f.invalid]={[f.valid]:true};
      scale[f.marks]=[];
      scale[f.builder]={[f.rebuild](){log.push('invert',scale[f.marks]===null)}};
      let refreshed=false;
      scale[f.refresh]=()=>{
       log.push('format',scale[f.options].mode);
       if(reenter&&!refreshed){refreshed=true;scale[f.change]({[f.mode]:3,[f.invert]:true})}
      };
      scale[f.channel]={[f.fire](a,b){log.push('event',a[f.mode],a[f.auto],a[f.invert],b[f.mode],b[f.auto],b[f.invert])}};
      scale[f.change]({[f.mode]:target,[f.auto]:false,[f.invert]:true});
      const r=scale[f.stored];
      return log.concat(r?.[f.low](),r?.[f.high](),scale[f.invalid][f.valid]);
     }finally{
      keys.forEach((k,i)=>{if(saved[i])Object.defineProperty(scale,k,saved[i]);else delete scale[k]});
     }
    });
    if(logs[0].length!==logs[1].length||logs[0].some((v,i)=>!Object.is(v,logs[1][i])))
     throw Error('price mode change '+[previous,target,range,reenter]+' '+JSON.stringify(logs));
    count++;
   }
  }
 }
 return count;
}

function checkPublicPriceScales(charts,dev){
 const f=dev?{
  widget:'_private__chartWidget',model:'_internal_model',find:'_internal_findPriceScale',scale:'_internal_priceScale',
  width:'_internal_getPriceAxisWidth',options:'_internal_options',apply:'_internal_applyPriceScaleOptions',
  custom:'_internal_setCustomPriceRange',range:'_internal_priceRange',log:'_internal_isLog',move:'_internal_minMove',
  formula:'_internal_getLogFormula',digits:'_internal_logicalOffset',offset:'_internal_coordOffset',
  min:'_internal_minValue',max:'_internal_maxValue'
 }:{widget:'hv',model:'Qt',find:'Id',scale:'Ft',width:'DM',options:'N',apply:'Dd',
  custom:'Go',range:'ar',log:'ho',move:'S_',formula:'lo',digits:'Ol',offset:'Nl',min:'Je',max:'Qe'};
 let count=0;
 for(const id of ['left','right','overlay'])for(const pane of [undefined,null,2])for(const log of [false,true])
  for(const move of [0,.000000001,.0001,.125,1,25])for(const bounds of [null,[-4.8,3.15],[-1e-16,-0]]){
   const runs=charts.map(chart=>{
    const api=chart.priceScale(id,pane),events=[];
    const scale={
     [f.options](){events.push('options');return {ref:true}},[f.custom](r){events.push('custom',r[f.min](),r[f.max]())},
     [f.range](){return bounds&&{[f.min]:()=>bounds[0],[f.max]:()=>bounds[1]}},[f.log]:()=>log,[f.move]:()=>move,
     [f.formula]:()=>({[f.digits]:4,[f.offset]:.0001})
    };
    const model={[f.apply](id,o,p){events.push('apply',id,p,o.autoScale)},[f.find](id,p){events.push('find',id,p);return {[f.scale]:scale}}};
    api[f.widget]={[f.model]:()=>model,[f.width](id){events.push('width',id);return 75}};
    events.push(api.width(),api.options().ref);
    const r=api.getVisibleRange();
    events.push(r?.from,r?.to);
    api.setVisibleRange({from:11.25,to:18.5});api.setAutoScale(true);
    return events;
   });
   if(runs[0].length!==runs[1].length||runs[0].some((v,i)=>!Object.is(v,runs[1][i])))
    throw Error('public price scale '+JSON.stringify([id,pane,log,move,bounds,runs]));
   count++;
  }
 return count;
}

function checkSeriesPriceLayout(scales,dev){
 const f=dev?{
  options:'_private__options',height:'_private__height',set:'_internal_setHeight',inner:'_internal_internalHeight',
  top:'_private__topMarginPx',bottom:'_private__bottomMarginPx',above:'_private__marginAbove',below:'_private__marginBelow',
  cache:'_private__internalHeightCache',marks:'_private__marksCache',valid:'_private__makeSureItIsValid',
  range:'_internal_priceRange',lo:'_internal_minValue',hi:'_internal_maxValue',points:'_internal_pointsArrayToCoordinates',
  bars:'_internal_barPricesToCoordinates',price:'_internal_price',y:'_internal_y',
  prices:['_internal_open','_internal_high','_internal_low','_internal_close'],ys:['_internal_openY','_internal_highY','_internal_lowY','_internal_closeY']
 }:{
  options:'yn',height:'oo',set:'$o',inner:'jo',top:'qo',bottom:'Yo',above:'vo',below:'mo',
  cache:'_o',marks:'Co',valid:'Ko',range:'ar',lo:'Je',hi:'Qe',points:'Jo',bars:'t_',price:'Mt',y:'ut',
  prices:['jr','qr','Yr','Kr'],ys:['i_','n_','s_','e_']
 };
 let count=0;
 for(const mode of [0,1,2,3])for(const inverted of [false,true])for(const base of [-12.75,0,17.125])
  for(const height of [0,1,219.5])for(const window of [undefined,{from:1,to:6},{from:3,to:3}]){
   const values=scales.map(scale=>{
    const keys=['options','height','above','below','cache','marks','valid','range'].map(k=>f[k]);
    const saved=keys.map(k=>Object.getOwnPropertyDescriptor(scale,k));
    try{
     scale[f.options]={...scale[f.options],mode,invertScale:inverted,scaleMargins:{top:.065,bottom:.243}};
     scale[f.above]=2.25;scale[f.below]=3.5;scale[f.height]=1;scale[f.cache]=11;scale[f.marks]='existing';
     scale[f.valid]=()=>{};
     scale[f.range]=()=>({[f.lo]:()=>-17.25,[f.hi]:()=>37.7});
     scale[f.set](height);
     const numbers=[-19.25,Infinity,NaN,-0,1e-16,4.625,107];
     const points=numbers.map(n=>({[f.price]:n,[f.y]:-999}));
     const bars=numbers.map(n=>Object.fromEntries([...f.prices.map((key,i)=>[key,n+i*.25]),...f.ys.map(key=>[key,-999])]));
     scale[f.points](points,base,window);
     scale[f.bars](bars,base,window);
     return [scale[f.top](),scale[f.bottom](),scale[f.inner](),scale[f.cache],scale[f.marks],
      ...points.map(p=>p[f.y]),...bars.flatMap(p=>f.ys.map(k=>p[k]))];
    }finally{keys.forEach((k,i)=>{if(saved[i])Object.defineProperty(scale,k,saved[i]);else delete scale[k]})}
   });
   if(values[0].some((v,i)=>!Object.is(v,values[1][i])))throw Error('series price projection '+[mode,inverted,base,height,JSON.stringify(window)]+' '+JSON.stringify(values));
   count++;
  }
 return count;
}

async function checkAutoScale(charts){
 const dev=Boolean(charts[0].timeScale()._private__timeScale);
 const f=dev?{source:'_internal__series',scale:'_internal_priceScale',range:'_internal_priceRange',
  low:'_internal_minValue',high:'_internal_maxValue',above:'_private__marginAbove',below:'_private__marginBelow',
  formula:'_private__logFormula',digits:'_internal_logicalOffset',offset:'_internal_coordOffset'}:
  {source:'ae',scale:'Ft',range:'ar',low:'Je',high:'Qe',above:'vo',below:'mo',formula:'ko',digits:'Ol',offset:'Nl'};
 const id='bounds-test',stamp=1704067200;
 const main=charts.map(chart=>chart.addSeries(LineSeries,{priceScaleId:id},1));
 const other=charts.map(chart=>chart.addSeries(LineSeries,{priceScaleId:id},1));
 let count=0;
 try{
  for(const mode of [0,1,2,3])for(const [base,high,delta,visible] of [
   [4,9,8,true],[0,5,-1,true],[-9,-3,1,true],[.000000015,.000000016,3e-10,true],
   [90,90,0,false],[31,41,2,false],
  ]){
   charts.forEach((chart,i)=>{
    main[i].setData([{time:stamp,value:base},{time:stamp+60,value:high}]);
    other[i].setData([{time:stamp,value:high+delta},{time:stamp+60,value:base+delta}]);
    main[i].applyOptions({autoscaleInfoProvider:()=>({priceRange:{minValue:base,maxValue:high},margins:{above:3,below:7}})});
    other[i].applyOptions({visible,autoscaleInfoProvider:()=>({priceRange:{minValue:base+delta,maxValue:high+delta},margins:{above:11,below:2}})});
    main[i].priceScale().applyOptions({mode,autoScale:true,ensureEdgeTickMarksVisible:count%2===0});
    chart.timeScale().fitContent();
   });
   await new Promise(r=>requestAnimationFrame(r));
   const [a,b]=main.map(s=>{const host=s[f.source][f.scale](),r=host[f.range](),form=host[f.formula];
    return [r?.[f.low](),r?.[f.high](),host[f.above],host[f.below],form[f.digits],form[f.offset],s.priceToCoordinate(base),s.priceToCoordinate(high)]});
   if(count===0){
    const scales=main.map(s=>s[f.source][f.scale]());
    count+=checkPriceRangeObjects(scales.map(s=>s[f.range]().constructor),dev);
    count+=checkPriceModeChanges(scales,dev);
    count+=checkSeriesPriceLayout(scales,dev);
    count+=checkPublicPriceScales(charts,dev);
   }
   if(a.some((x,i)=>!Object.is(x,b[i])))throw Error('price autoscale '+[mode,base,high,visible]+' '+JSON.stringify([a,b]));
   count++;
  }
 }finally{charts.forEach((c,i)=>{c.removeSeries(other[i]);c.removeSeries(main[i])})}
 return count;
}

async function checkPaneMomentum(charts){
 const dev=Boolean(charts[0].timeScale()._private__timeScale);
 const f=dev?{widget:'_private__chartWidget',panes:'_private__paneWidgets',model:'_private__model',
  move:'_private__pressedMouseTouchMoveEvent',end:'_private__endScroll',touch:'_internal_isTouch',
  animate:'_internal_setTimeScaleAnimation',position:'_internal_getPosition',finished:'_internal_finished',
  track:'_private__startTrackPoint',long:'_private__longTap'}:
  {widget:'hv',panes:'nM',model:'sn',move:'cw',end:'dw',touch:'Jp',animate:'ps',position:'Gc',finished:'Kc',track:'Km',long:'Ym'};
 const all=charts.map(c=>[c.addSeries(LineSeries,{},0),c.addSeries(LineSeries,{},1)]);
 const data=Array.from({length:160},(_,i)=>({time:1704067200+i*60,value:20+i%11}));
 all.flat().forEach(s=>s.setData(data));
 await new Promise(requestAnimationFrame);
 let cases=0,animated=0;
 try{
  for(const pane of [0,1])for(const touch of [false,true])for(const kind of [
   'forward','reverse','repeat time','repeat position','late','capped','slow','vertical','no inertia','disabled','tracking','long press'
  ]){
   const moves=kind==='reverse'?[110,102,80,55,87,94]:
    kind==='vertical'?[110,110,110,110,110,110]:kind==='slow'?[110,109,108,107,106,105]:
    kind==='repeat position'?[110,102,82,82,82,82]:[110,102,80,54,35,12];
   const times=kind==='repeat time'?[0,4,12,12,20,25]:kind==='capped'?[0,1,2,3,4,5]:[0,8,18,28,38,48];
   const release=times.at(-1)+(kind==='late'?51:2);
   for(const chart of charts){
    chart.applyOptions({handleScroll:{pressedMouseMove:kind!=='disabled',horzTouchDrag:kind!=='disabled',vertTouchDrag:kind!=='disabled'},
      kineticScroll:{touch:kind!=='no inertia',mouse:kind!=='no inertia'}});
    chart.timeScale().setVisibleLogicalRange({from:40,to:95});
   }
   await new Promise(requestAnimationFrame);
   const logs=charts.map((chart,i)=>{
    const scale=chart.timeScale(),series=all[i][pane];
    const widget=chart[f.widget][f.panes][pane],model=widget[f.model](),orig=model[f.animate];
    const track=widget[f.track],long=widget[f.long];
    widget[f.track]=kind==='tracking'?{x:8,y:9}:null;
    widget[f.long]=kind==='long press';
    const prev=Object.getOwnPropertyDescriptor(performance,'now');
    let time=0,ani;
    Object.defineProperty(performance,'now',{value:()=>time,configurable:true});
    model[f.animate]=(a)=>{ani=a};
    try{
     const log=[];
     for(let k=0;k<moves.length;k++){
      time=times[k];
      widget[f.move]({clientX:moves[k],clientY:60-k*3,localX:moves[k],localY:60-k*3,[f.touch]:touch});
      log.push(scale.scrollPosition(),series.priceToCoordinate(22));
     }
     time=release;
     widget[f.end]({});
     log.push(Boolean(ani));
     if(ani){
      if(i===0)animated++;
      for(const t of [-1,0,1,18,50,100,400,1000,1500,3000,8000]){
       log.push(ani[f.position](release+t),ani[f.finished](release+t));
      }
     }
     return log;
    }finally{
     widget[f.track]=track;widget[f.long]=long;model[f.animate]=orig;
     if(prev)Object.defineProperty(performance,'now',prev);else delete performance.now;
    }
   });
   if(logs[0].length!==logs[1].length||logs[0].some((n,i)=>!Object.is(n,logs[1][i])))
    throw Error('pane momentum '+[pane,touch,kind]+' '+JSON.stringify(logs));
   cases++;
  }
  if(animated<12)throw Error('kinetic animation never started in enough fixtures '+animated);
 }finally{charts.forEach((c,i)=>all[i].forEach(s=>c.removeSeries(s)))}
 return cases;
}

async function checkFrameUpdates(charts){
 const f=charts[0]._private__chartWidget?{
  widget:'_private__chartWidget',model:'_private__model',pending:'_private__invalidateMask',full:'_internal_fullUpdate',send:'_private__invalidateHandler',
  draw:'_private__drawImpl',sync:'_private__updateGui',autoScale:'_private__applyMomentaryAutoScale',timeScale:'_private__applyTimeScaleInvalidations',
  axis:'_private__timeAxisWidget',update:'_internal_update',panes:'_private__paneWidgets',priceAxes:'_internal_updatePriceAxisWidgets',paint:'_internal_paint',
  merge:'_internal_merge',level:'_private__globalLevel',dirty:'_private__invalidatedPanes',queue:'_private__timeScaleInvalidations',
  kind:'_internal_type',value:'_internal_value',paneLevel:'_internal_level',auto:'_internal_autoScale',
 }:{widget:'hv',model:'sn',pending:'aM',full:'ka',send:'gd',draw:'yM',sync:'OM',autoScale:'NM',timeScale:'FM',
  axis:'vM',update:'Pt',panes:'nM',priceAxes:'hw',paint:'Rm',merge:'Ss',level:'ss',dirty:'ts',queue:'ns',kind:'ds',value:'Wt',paneLevel:'rs',auto:'hs'};
 const hosts=charts.map(c=>c[f.widget]);
 const types=hosts.map(host=>{
  host[f.model][f.full]();return host[f.pending].constructor;
 });
 await new Promise(requestAnimationFrame);
 const snapshot=mask=>[mask[f.level],[...mask[f.dirty]],[...mask[f.queue]].map(op=>[op[f.kind],op[f.value]])];
 const ops=[[],[0],[1],[4],[2],[3],[5],[6],[5,6],[6,3,5]];
 let count=0;
 // Feed independent native and original chart instances the same redraw requests.
 for(const a of ops)for(const b of ops){
  const logs=hosts.map((host,i)=>{
   const Mask=types[i],left=new Mask(1),right=new Mask(2);
   left[f.dirty].set(0,{[f.paneLevel]:2,[f.auto]:true});
   right[f.dirty].set(0,{[f.paneLevel]:1,[f.auto]:false});
   right[f.dirty].set(1,{[f.paneLevel]:3});
   for(const [mask,actions] of [[left,a],[right,b]]){
    actions.forEach((kind,j)=>mask[f.queue].push({[f.kind]:kind,[f.value]:10*kind+j}));
   }
   host[f.pending]=null;
   host[f.model][f.send](left);host[f.model][f.send](right);
   const result=snapshot(host[f.pending]);host[f.pending]=null;
   return result;
  });
  if(JSON.stringify(logs[0])!==JSON.stringify(logs[1]))throw Error('time update order '+JSON.stringify([a,b,logs]));
  count++;
 }
 for(const level of [0,1,2,3])for(const deferred of [null,1,2,3]){
  const logs=hosts.map((host,i)=>{
   const Mask=types[i],mask=new Mask(level),pending=deferred===null?null:new Mask(deferred);
   const undo=[],log=[];
   function replace(obj,key,fn){const old=obj[key];obj[key]=fn;undo.push(()=>{obj[key]=old})}
   const name=m=>m===mask?'original':'deferred';
   try{
    host[f.pending]=null;
    replace(host,f.sync,()=>log.push('sync'));
    replace(host,f.autoScale,m=>log.push(['autoscale',name(m)]));
    replace(host,f.timeScale,(m,t)=>log.push(['timescale',name(m),t]));
    replace(host[f.axis],f.update,()=>{log.push('axis');host[f.pending]=pending});
    for(const [index,pane] of host[f.panes].entries())replace(pane,f.priceAxes,()=>log.push(['price',index]));
    replace(host,f.paint,m=>log.push(['paint',name(m)]));
    host[f.draw](mask,375);
    return [...log,host[f.pending]===null];
   }finally{undo.reverse().forEach(fn=>fn());host[f.pending]=null}
  });
  if(JSON.stringify(logs[0])!==JSON.stringify(logs[1]))throw Error('deferred frame '+JSON.stringify([level,deferred,logs]));
  count++;
 }
 await new Promise(requestAnimationFrame);
 return count;
}

async function checkFrameDispatch(charts) {
 const dev=Boolean(charts[0]._private__chartWidget);
 const f=dev?{
  widget:'_private__chartWidget',model:'_private__model',scale:'_internal_timeScale',animate:'_internal_setTimeScaleAnimation',
  scroll:'_internal_scrollToOffsetAnimated',source:'_private__rightOffset',position:'_internal_getPosition',finished:'_internal_finished',
  send:'_private__invalidateHandler',pending:'_private__invalidateMask',planned:'_private__drawPlanned',raf:'_private__drawRafId',
  full:'_internal_fullUpdate',draw:'_private__drawImpl',queue:'_private__timeScaleInvalidations',level:'_private__globalLevel',
  kind:'_internal_type',value:'_internal_value',dirty:'_private__invalidatedPanes',paneLevel:'_internal_level',auto:'_internal_autoScale',
  paint:'_internal_paint',widgets:'_private__paneWidgets',axis:'_private__timeAxisWidget',options:'_private__options',
  autoScale:'_private__applyMomentaryAutoScale',models:'_internal_panes',paneAuto:'_internal_momentaryAutoScale',
 }:{widget:'hv',model:'sn',scale:'Et',animate:'ps',scroll:'Yc',source:'lc',position:'Gc',finished:'Kc',send:'gd',
  pending:'aM',planned:'lM',raf:'eM',full:'ka',draw:'yM',queue:'ns',level:'ss',kind:'ds',value:'Wt',
  dirty:'ts',paneLevel:'rs',auto:'hs',paint:'Rm',widgets:'nM',axis:'vM',options:'yn',autoScale:'NM',models:'Gn',paneAuto:'lu'};
 const hosts=charts.map(c=>c[f.widget]);
 const masks=hosts.map(host=>{host[f.model][f.full]();return host[f.pending].constructor});
 await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
 let comparisons=0;
 function compare(name,exercise){
  const results=hosts.map((host,index)=>{
   const undo=[];
   function swap(obj,key,value){
    const descriptor=Object.getOwnPropertyDescriptor(obj,key);
    Object.defineProperty(obj,key,{value,configurable:true,writable:true});
    undo.push(()=>{if(descriptor)Object.defineProperty(obj,key,descriptor);else delete obj[key]});
   }
   try{return exercise(host,masks[index],swap,index)}
   finally{undo.reverse().forEach(fn=>fn())}
  });
  if(JSON.stringify(results[0])!==JSON.stringify(results[1]))throw Error(name+' '+JSON.stringify(results));
  comparisons++;
 }
 for(const offset of [-17.25,0,37.5,'12',NaN,Infinity])for(const duration of [undefined,0,12.5,1000]){
  compare('animated scroll '+[offset,duration],(host,Mask,swap)=>{
   const model=host[f.model],scale=model[f.scale]();
   const samples=[];
   swap(performance,'now',()=>77);
   swap(scale,f.source,-8.5);
   swap(model,f.animate,animation=>{
    for(const time of [-19,77,80.25,89.5,477,1234]){
     const value=animation[f.position](time);
     samples.push([time,animation[f.finished](time),typeof value,value]);
    }
   });
   try{scale[f.scroll](offset,duration)}catch(e){samples.push([e.name,e.message])}
   return samples;
  });
 }
 for(const state of ['normal','drained','reentrant'])for(const finished of [true,false]){
  compare('scheduled frame '+[state,finished],(host,Mask,swap)=>{
   const model=host[f.model],calls=[],frames=[];
   swap(host,f.pending,null);swap(host,f.planned,false);swap(host,f.raf,0);
   swap(window,'requestAnimationFrame',fn=>{frames.push(fn);calls.push('requested');return frames.length});
   swap(model,f.animate,motion=>calls.push(['continue',motion.label]));
   const mask=new Mask(2);
   const anim=(label,done)=>({label,[f.finished](time){calls.push([label,time]);return done}});
   mask[f.queue].push({[f.kind]:5,[f.value]:anim('first',finished)},{[f.kind]:5,[f.value]:anim('next',false)});
   swap(host,f.draw,(value,time)=>{
    calls.push(['draw',value[f.level],time,host[f.pending]===null,host[f.planned],host[f.raf]]);
    if(state==='reentrant'&&frames.length===1)model[f.send](new Mask(1));
   });
   model[f.send](mask);model[f.send](new Mask(1));
   calls.push(['before',host[f.planned],host[f.raf]]);
   if(state==='drained')host[f.pending]=null;
   for(let i=0;i<frames.length;i++)frames[i](210+i);
   return [...calls,['after',host[f.planned],host[f.raf],host[f.pending]===null]];
  });
 }
 for(const level of [0,1,2,3])for(const local of [undefined,0,1,2,3])for(const visible of [true,false]){
  compare('pane and time-axis paint '+[level,local,visible],(host,Mask,swap)=>{
   const mask=new Mask(level),calls=[];
   swap(host[f.options].timeScale,'visible',visible);
   if(local!==undefined)mask[f.dirty].set(0,{[f.paneLevel]:local,[f.auto]:Boolean(local%2)});
   host[f.widgets].forEach((widget,i)=>swap(widget,f.paint,v=>calls.push(['pane',i,v])));
   host[f.model][f.models]().forEach((pane,i)=>swap(pane,f.paneAuto,()=>calls.push(['auto',i])));
   swap(host[f.axis],f.paint,v=>calls.push(['axis',v]));
   host[f.autoScale](mask);host[f.paint](mask);host[f.paint]();
   return calls;
  });
 }
 return comparisons;
}

async function checkPaneTracking(charts){
 const dev=Boolean(charts[0].timeScale()._private__timeScale);
 const f=dev?{widget:'_private__chartWidget',panes:'_private__paneWidgets',model:'_private__model',
  anchor:'_private__startTrackPoint',original:'_private__initCrosshairPosition',exit:'_private__exitTrackingModeOnNextTry',
  long:'_private__longTap',cross:'_internal_crosshairSource',x:'_internal_appliedX',y:'_internal_appliedY',visible:'_internal_visible',
  start:'_internal_touchStartEvent',move:'_internal_touchMoveEvent',end:'_internal_touchEndEvent',longTap:'_internal_longTapEvent',
  mouse:'_internal_mouseMoveEvent',set:'_private__setCrosshairPosition',touch:'_internal_isTouch'}:
  {widget:'hv',panes:'nM',model:'sn',anchor:'Km',original:'Zm',exit:'Gm',long:'Ym',cross:'Vd',x:'ni',y:'si',visible:'It',
   start:'Op',move:'Tp',end:'Vp',longTap:'Xp',mouse:'Sp',set:'lw',touch:'Jp'};
 const series=charts.map(c=>[c.addSeries(LineSeries,{},0),c.addSeries(LineSeries,{},1)]);
 const data=Array.from({length:48},(_,i)=>({time:1704067200+i*60,value:100+Math.sin(i)}));
 series.flat().forEach(s=>s.setData(data));
 const gestures=[
  ['start','end'],['start','longTap','end'],['start','longTap','move','end'],
  ['start','longTap','end','start','end'],['start','longTap','move','end','start','move','end'],
  ['start','longTap','longTap','move','mouse','end'],['set','start','longTap','move','end'],
  ['start','longTap','move','clear','start','move','end'],
 ];
 let cases=0;
 try{
  for(const pane of [0,1])for(const exitMode of [0,1])for(const actions of gestures){
   charts.forEach(c=>{c.applyOptions({trackingMode:{exitMode}});c.timeScale().fitContent();c.clearCrosshairPosition()});
   await new Promise(requestAnimationFrame);
   const replay=chart=>{
    const w=chart[f.widget][f.panes][pane],cross=w[f.model]()[f.cross](),log=[];
    w[f.long]=false;w[f.anchor]=null;w[f.original]=null;w[f.exit]=false;
    actions.forEach((name,i)=>{
     const x=[15,84.25,-33,9000,74.5,19,88][i],y=[12,32.75,900,-50,50,3,22][i];
     const e={clientX:x,clientY:y,localX:x,localY:y,[f.touch]:name!=='mouse'};
     if(name==='clear')chart.clearCrosshairPosition();
     else if(name==='set')w[f.set](x,y,e);
     else w[f[name]](e);
     log.push(JSON.stringify([w[f.long],w[f.exit],w[f.anchor],w[f.original],cross[f.visible](),cross[f.x](),cross[f.y]()]));
    });
    return log;
   };
   const [a,b]=charts.map(replay);
   if(a.some((entry,i)=>entry!==b[i]))throw Error('pane tracking '+[pane,exitMode,actions]+' '+JSON.stringify([a,b]));
   cases++;
  }
 }finally{charts.forEach((c,i)=>{c.applyOptions({trackingMode:{exitMode:1}});c.clearCrosshairPosition();series[i].forEach(s=>c.removeSeries(s))})}
 return cases;
}

async function checkPriceGestures(charts){
 const dev=Boolean(charts[0].timeScale()._private__timeScale);
 const f=dev?{source:'_internal__series',scale:'_internal_priceScale',range:'_internal_priceRange',
   low:'_internal_minValue',high:'_internal_maxValue',zoom:['_internal_startScale','_internal_scaleTo','_internal_endScale'],
   pan:['_internal_startScroll','_internal_scrollTo','_internal_endScroll']}:
   {source:'ae',scale:'Ft',range:'ar',low:'Je',high:'Qe',zoom:['u_','c_','d_'],pan:['f_','p_','v_']};
 let count=0;
 for(const [id,pane] of [['left',0],['right',1],['overlay-test',1]]){
  const series=charts.map(chart=>chart.addSeries(LineSeries,{priceScaleId:id},pane));
  const hosts=series.map(s=>s[f.source][f.scale]());
  const api=series.map(s=>s.priceScale());
  const range=host=>{const r=host[f.range]();return r?[r[f.low](),r[f.high]()]:[]};
  const verify=(label)=>{
   const left=range(hosts[0]),right=range(hosts[1]);
   if(left.length!==right.length||left.some((n,i)=>!Object.is(n,right[i])))throw Error('pane price gesture '+label+' '+JSON.stringify([left,right]));
   for(const price of [-75.5,0,.25,99.25]){
    if(!Object.is(series[0].priceToCoordinate(price),series[1].priceToCoordinate(price)))throw Error('pane price coordinate '+label);
   }
  };
  try {
   series.forEach(s=>s.setData(Array.from({length:30},(_,i)=>({time:1704067200+i*60,value:25+i%7+i/11}))));
   charts.forEach(c=>c.timeScale().fitContent());
   for(const mode of [0,1,2,3])for(const invertScale of [false,true]){
    api.forEach(s=>s.applyOptions({mode,invertScale,autoScale:true,scaleMargins:{top:.17,bottom:.08}}));
    await new Promise(r=>requestAnimationFrame(r));
    verify('initial');
    for(const [action,automatic] of [[f.pan,true],[f.zoom,true],[f.pan,false]]){
     if(!automatic)api.forEach(s=>s.setAutoScale(false));
     hosts.forEach(h=>h[action[0]](37.625));
     for(const y of [-20.5,37.625,43.875,125,500]){
      hosts.forEach(h=>h[action[1]](y));
      verify([id,pane,mode,invertScale,action,y]);
     }
     hosts.forEach(h=>h[action[2]]());
    }
    count++;
   }
  }finally{charts.forEach((c,i)=>c.removeSeries(series[i]))}
 }
 return count;
}

function checkSeriesCommit(module){
 const parents=[0,1].map(()=>document.body.appendChild(document.createElement('div')));
 const options={width:340,height:140,layout:{attributionLogo:false}};
 const charts=[createChart(parents[0],options),createMarketChart(parents[1],module,options)];
 const dev='_private__dataLayer' in charts[0],present=dev?'_private__indicesWithData':'ec';
 const revision=dev?'_private__indicesWithDataUpdateId':'rc';
 const axes=charts.map(c=>c.timeScale());
 const underlying=axes.map(a=>a[dev?'_private__timeScale':'ia']);
 const events=[[],[]];let count=0;
 axes.forEach((a,i)=>a.subscribeVisibleLogicalRangeChange(r=>events[i].push(r)));
 try{
  for(const ignore of [false,true])for(const shift of [false,true])for(const afterSpace of [false,true])for(const atEnd of [false,true]){
   charts.forEach(c=>c.applyOptions({timeScale:{ignoreWhitespaceIndices:ignore,
    shiftVisibleRangeOnNewBar:shift,allowShiftVisibleRangeOnWhitespaceReplacement:afterSpace}}));
   const main=charts.map(c=>c.addSeries(LineSeries)),other=charts.map(c=>c.addSeries(HistogramSeries));
   const origins=underlying.map(s=>s[revision]);
   const initial=Array.from({length:36},(_,i)=>i%3===0?{time:100+i}:{time:100+i,value:i});
   try{
    const steps=[
     i=>main[i].setData(structuredClone(initial)), i=>other[i].setData([{time:101,value:6},{time:137}]),
     i=>axes[i].setVisibleLogicalRange(atEnd?{from:20,to:36}:{from:4,to:19}),
     i=>main[i].update({time:137,value:9}), i=>main[i].update({time:138,value:10}),
     i=>other[i].setData([{time:85,value:4},{time:98,value:2},{time:101,value:7},{time:139}]),
     i=>main[i].update({time:103,value:4},true), i=>main[i].pop(2),
     i=>other[i].setData([]), i=>main[i].setData([]),
    ];
    for(const [step,change] of steps.entries()){
     events.forEach(v=>v.length=0);
     const results=charts.map((_,i)=>{
      change(i);
      return [axes[i].getVisibleLogicalRange(),axes[i].scrollPosition(),[...underlying[i][present]],
       underlying[i][revision]-origins[i],main[i].data(),other[i].data(),events[i]];
     });
     if(JSON.stringify(results[0])!==JSON.stringify(results[1]))throw Error('Series reindex '+[ignore,shift,afterSpace,atEnd,step]+' '+JSON.stringify(results));
     count++;
    }
   }finally{charts.forEach((c,i)=>{c.removeSeries(other[i]);c.removeSeries(main[i])})}
  }
 }finally{charts.forEach(c=>c.remove());parents.forEach(e=>e.remove())}
 return count;
}

function checkSeriesInputs(charts){
 const dev='_private__timeScale' in charts[0].timeScale();
 const [layerKey,set,update]=dev?['_private__dataLayer','_internal_setSeriesData','_internal_updateSeriesData']:['ub','og','pg'];
 const limit=Number.MAX_SAFE_INTEGER/100;
 let count=0;
 for(const type of [LineSeries,HistogramSeries,AreaSeries,BaselineSeries,BarSeries,CandlestickSeries,'custom']){
  const series=charts.map(chart=>type==='custom'?chart.addCustomSeries({
   defaultOptions:()=>({...customSeriesDefaultOptions,color:'#555555'}),priceValueBuilder:()=>[1],
   isWhitespace:()=>false,update(){},renderer:()=>({draw(){}}),
  }):chart.addSeries(type));
  const originals=charts.map(c=>[c[layerKey][set],c[layerKey][update]]);
  try{
   // Stop at the first data-layer mutation, so invalid production inputs cannot corrupt
   // the next case. Bulk/history tests below exercise the real writes and notifications.
   for(const chart of charts){
    chart[layerKey][set]=()=>{throw Error('accepted bulk')};
    chart[layerKey][update]=(_,bar,historical)=>{throw Error('accepted update '+historical)};
   }
   const checked=(label,invoke)=>{
    const values=series.map(v=>{try{invoke(v);return 'returned'}catch(e){return [e.name,e.message]}});
    if(JSON.stringify(values[0])!==JSON.stringify(values[1]))throw Error('Series input '+label+' '+JSON.stringify(values));
    count++;
   };
   for(const times of [[],[1],[1,2],[1,1],[2,1],['2024-01-01','2024-01-02'],
      ['2024-01-02','2024-01-01'],[1,{year:1970,month:1,day:3}],[1,'invalid']]){
    checked('time '+JSON.stringify(times),s=>s.setData(times.map(time=>({time,value:7}))));
   }
   for(const field of ['value','open','high','low','close']){
    for(const value of [undefined,null,0,1.5,-1.5,limit,-limit,limit+1,-limit-1,NaN,Infinity,'12',{}]){
     const row={time:12,value:1,open:1,high:2,low:0,close:1,[field]:value};
     checked('bulk '+field+' '+String(value),s=>s.setData([{...row}]));
     checked('update '+field+' '+String(value),s=>s.update({...row},true));
    }
   }
   checked('whitespace',s=>s.update({time:10}));
   checked('order first',s=>s.setData([{time:2,open:'bad',value:'bad'},{time:1}]));
  }finally{
   charts.forEach((c,i)=>{[c[layerKey][set],c[layerKey][update]]=originals[i];c.removeSeries(series[i])});
  }
 }
 return count;
}

async function checkBulkSeries(charts){
 let count=0;
 const colors={color:'#009988',lineColor:'#11aa44',topColor:'#888800',bottomColor:'#226644',
  topLineColor:'#ffaa00',bottomLineColor:'#aa00ff',topFillColor1:'#009900',topFillColor2:'#007700',
  bottomFillColor1:'#880000',bottomFillColor2:'#bb0000',borderColor:'#443322',wickColor:'#0066bb'};
 for(const type of [LineSeries,HistogramSeries,BarSeries,AreaSeries,BaselineSeries,CandlestickSeries,'custom']){
  const builder=[[],[]],events=[[],[]],onValue=[null,null];
  const series=charts.map((chart,i)=>type==='custom'?chart.addCustomSeries({
   defaultOptions:()=>({...customSeriesDefaultOptions,color:'#778899'}),
   priceValueBuilder:item=>{builder[i].push(item.tag);onValue[i]?.(item);return item.levels},
   isWhitespace:item=>!item.levels,update(){},renderer:()=>({draw(){}}),
  }):chart.addSeries(type));
  series.forEach((v,i)=>v.subscribeDataChanged(e=>events[i].push(e)));
  try{
   for(const sequence of [[2,4,6,7,8],[1,3,4,6,7,8,9]]){
    for(let i=0;i<2;i++){
     const data=sequence.map((n,j)=>{
      const time={year:2024,month:1,day:n},customValues={level:n,note:'自定义'};
      if(j===1)return {time,customValues};
      if(type==='custom')return {time,customValues,levels:[-n,n+7,n/4],color:colors.color,tag:n};
      if(type===BarSeries||type===CandlestickSeries)return {time,...colors,customValues,open:n,high:n+2,low:n-1,close:n+1};
      return {time,...colors,customValues,value:n*1.2};
     });
     series[i].setData(data);
    }
    const snapshot=(s,i)=>JSON.stringify([s.data(),Array.from({length:16},(_,j)=>[-1,0,1].map(d=>s.dataByIndex(j,d))),builder[i],events[i]]);
    if(snapshot(series[0],0)!==snapshot(series[1],1))throw Error('bulk history '+(type.type||type)+' '+sequence);
    count++;
   }
   for(const [day,historical,blank] of [[9,false,true],[9,false,false],[3,true,false],[4,true,true],[2,true,false],[1,false,false],[12,false,false]]){
    const snapshots=series.map((v,i)=>{
     const point={time:{year:2024,month:1,day},customValues:{tag:'修正'}};
     if(!blank){
      if(type==='custom')Object.assign(point,{levels:[22,4,5],tag:day});
      else if(type===BarSeries||type===CandlestickSeries)Object.assign(point,{open:6,high:7,low:4,close:5});
      else point.value=5;
     }
     let error;
     try{v.update(point,historical)}catch(e){error=[e.name,e.message]}
     return JSON.stringify([v.data(),v.dataByIndex(day-1),builder[i],events[i],error]);
    });
    if(snapshots[0]!==snapshots[1])throw Error('live series '+(type.type||type)+' '+[day,historical,blank]+' '+snapshots);
    count++;
   }
   const actions=series.map((s,i)=>{
    const trace=[];
    const later=kind=>trace.push('later:'+kind);
    const first=kind=>{trace.push('first:'+kind);s.unsubscribeDataChanged(first);s.subscribeDataChanged(later)};
    s.subscribeDataChanged(first);s.subscribeDataChanged(first);
    const row=s.data()[0],metadata=row?.customValues;
    if(row){row.extra='isolated';trace.push(!('extra' in s.data()[0]),metadata===s.data()[0].customValues)}
    for(const count of [0,1,1.5,2]){
     const popped=s.pop(count);trace.push(popped,events[i].slice());
    }
    return trace;
   });
   if(JSON.stringify(actions[0])!==JSON.stringify(actions[1]))throw Error('series popup or callbacks '+(type.type||type));
   count+=5;
   if(type==='custom'){
    for(const fail of [false,true,false]){
     const snapshots=series.map((v,i)=>{
      const rows=[{time:1704067200,levels:[1,-0,0],tag:1},{time:1704240000,levels:[9,4],tag:2}];
      onValue[i]=item=>{
       if(item.tag===1){rows[1].time+=86400;rows[1].levels=[3,5,9]}
       if(item.tag===2&&fail)throw Error('fixture price callback');
      };
      let error;
      try{v.setData(rows)}catch(e){error=e.message}
      onValue[i]=null;
      return JSON.stringify([builder[i],events[i],v.data(),error]);
     });
     if(snapshots[0]!==snapshots[1])throw Error('series callback results '+snapshots);
     count++;
    }
   }
  }finally{charts.forEach((c,i)=>c.removeSeries(series[i]))}
 }
 return count;
}

function checkPublicPaneApi(charts){
 const dev='_private__chartWidget' in charts[0];
 const f=dev?{
  api:'_private__getPaneApi',widget:'_private__chartWidget',chart:'_internal__chartApi',getter:'_private__seriesApiGetter',
  model:'_internal_model',index:'_internal_getPaneIndex',height:'_internal_height',resize:'_internal_changePanesHeight',
  stretch:'_internal_stretchFactor',setStretch:'_internal_setStretchFactor',full:'_internal_fullUpdate',
  widgets:'_internal_paneWidgets',move:'_internal_movePane',series:'_internal_series',element:'_internal_getElement',
  attach:'_internal_attachPrimitive',detach:'_internal_detachPrimitive',scale:'_internal_priceScaleById',
  preserve:'_internal_preserveEmptyPane',setPreserve:'_internal_setPreserveEmptyPane',width:'_internal_getPriceAxisWidth'
 }:{api:'bb',widget:'hv',chart:'qg',getter:'jg',model:'Qt',index:'_f',height:'$t',resize:'Ld',stretch:'F_',setStretch:'W_',
    full:'ka',widgets:'lv',move:'Od',series:'Y_',element:'fv',attach:'ol',detach:'_l',scale:'O_',preserve:'q_',setPreserve:'j_',width:'DM'};
 if(Object.getPrototypeOf(charts[0].panes()[0])===Object.getPrototypeOf(charts[1].panes()[0]))throw Error('main pane still uses reference API');
 const run=(chart,slot,available)=>{
  const calls=[],results=[];
  const log=(name,value)=>(...args)=>{calls.push([name,...args]);return value};
  const model={[f.index]:()=>{calls.push('index');return slot},[f.move]:log('move'),[f.resize]:log('size'),[f.full]:log('full')};
  const widget={[f.model]:()=>model,[f.widgets]:()=>{calls.push('widgets');return available===null?null:Array.from({length:available},(_,i)=>({[f.element]:log('element',i)}))},
                [f.width]:log('width',22)};
  const prim={attached(h){calls.push(['attached',h.chart===publicChart]);h.requestUpdate()},detached(){calls.push('detached')}};
  const publicChart={addSeries:log('add',12),addCustomSeries:log('custom',19)};
  const pane={[f.model]:()=>model,[f.series]:()=>['a','a','b'],[f.scale]:id=>id==='missing'?null:{},
              [f.attach]:p=>calls.push(['attach',p===prim]),[f.detach]:p=>calls.push(['detach',p===prim]),
              [f.height]:log('height',88),[f.stretch]:log('stretch',.75),[f.setStretch]:log('set stretch'),[f.preserve]:log('keep',true),[f.setPreserve]:log('set keep')};
  const api=chart[f.api](pane);
  if(api!==chart[f.api](pane))throw Error('pane lost identity');
  api[f.widget]=widget;api[f.chart]=publicChart;api[f.getter]=log('series',3);
  const read=fn=>{calls.length=0;let result;try{result=fn()}catch(e){result=[e.name,e.message]}results.push([result,calls.slice()])};
  read(()=>api.paneIndex());read(()=>api.getHeight());read(()=>api.setHeight(12.75));
  read(()=>api.getStretchFactor());read(()=>api.setStretchFactor(-1));
  read(()=>api.getSeries());read(()=>api.getHTMLElement());
  for(const dest of [-1,0,1,2,1.5,NaN])read(()=>api.moveTo(dest));
  read(()=>api.attachPrimitive(prim));read(()=>api.detachPrimitive(prim));
  read(()=>api.attachPrimitive({}));read(()=>api.preserveEmptyPane());read(()=>api.setPreserveEmptyPane(false));
  for(const id of ['right','overlay','missing'])read(()=>api.priceScale(id).width());
  read(()=>api.addSeries('line'));read(()=>api.addSeries('bar',{color:'red'}));
  read(()=>api.addCustomSeries('view'));read(()=>api.addCustomSeries('view',{},3));
  return results;
 };
 let total=0;
 for(const slot of [-1,0,1,2])for(const available of [null,0,1,2,3]){
  const [a,b]=charts.map(c=>run(c,slot,available));
  a.forEach((record,i)=>{if(JSON.stringify(record)!==JSON.stringify(b[i]))throw Error('pane public API '+JSON.stringify([slot,available,i,record,b[i]]));total++});
 }
 return total;
}

function checkPaneMembership(charts){
 let count=0;
 const outcomes=charts.map(chart=>{
  const observations=[],original=chart.panes().length,series=[],panes=[];
  function snap(name,action){
   let error=null;
   try{action()}catch(e){error=e.message}
   const state=chart.panes().map(p=>[p.preserveEmptyPane(),p.getSeries().map(s=>series.indexOf(s))]);
   observations.push([name,error,state,panes.map(p=>p.paneIndex())]);
  }
  for(const keep of [true,false,true])snap('create '+keep,()=>panes.push(chart.addPane(keep)));
  for(const [slot,scale] of [[original,'left'],[original+1,'overlay-A'],[999,'right'],[0,'overlay-B']]){
   snap('insert '+slot,()=>series.push(chart.addSeries(LineSeries,{priceScaleId:scale},slot)));
  }
  const swap=(a,b)=>snap('swap '+[a,b],()=>chart.swapPanes(a,b));
  swap(original,original+1);swap(original,original);swap(-1,original);swap(original,NaN);
  snap('reorder',()=>panes[2].moveTo(0));snap('already there',()=>panes[2].moveTo(0));
  snap('invalid move',()=>panes[1].moveTo(-1));
  for(const index of [original,0,999,0,-1,NaN])snap('transfer '+index,()=>series[1].moveToPane(index));
  for(const id of ['right','another','left'])snap('scale '+id,()=>series[1].applyOptions({priceScaleId:id}));
  for(const s of series)snap('remove',()=>chart.removeSeries(s));
  // Return the original live chart to its initial pane order before the next scenario.
  for(const pane of panes){
   const pos=pane.paneIndex();
   if(pos!==-1)chart.removePane(pos);
  }
  return observations;
 });
 for(let i=0;i<outcomes[0].length;i++){
  if(JSON.stringify(outcomes[0][i])!==JSON.stringify(outcomes[1][i]))throw Error('pane series membership '+JSON.stringify([outcomes[0][i],outcomes[1][i]]));
  count++;
 }
 return count;
}

function checkPaneSourceOrder(charts){
 const dev='_private__chartWidget' in charts[0];
 const f=dev?{widget:'_private__chartWidget',model:'_private__model',panes:'_internal_panes',
  source:'_internal__series',order:'_internal_setSeriesOrder',sorted:'_internal_orderedSources',render:'_internal_orderedSourcesForRendering',
  hovered:'_internal_hoveredSource',owner:'_internal_source',preferred:'_internal_defaultPriceScale',
  visible:'_internal_defaultVisiblePriceScale',id:'_internal_id',invalidate:'_private__invalidateSourceCaches',rank:'_internal_setZorder'}:
  {widget:'hv',model:'sn',panes:'Gn',source:'ae',order:'vu',sorted:'Dt',render:'_u',hovered:'cu',
   owner:'uu',preferred:'kn',visible:'Zs',id:'pl',invalidate:'Z_',rank:'_n'};
 const samples=charts.map(chart=>{
  const options=chart.options();
  const restore={hoveredSeriesOnTop:options.hoveredSeriesOnTop,defaultVisiblePriceScaleId:options.defaultVisiblePriceScaleId,
   leftPriceScale:{visible:options.leftPriceScale.visible},rightPriceScale:{visible:options.rightPriceScale.visible}};
  const api=chart.addPane(true),slot=api.paneIndex(),model=chart[f.widget][f.model],pane=model[f.panes]()[slot];
  const originalHover=model[f.hovered], series=[],sources=[],log=[];
  const ids=rows=>rows.map(source=>sources.indexOf(source));
  const axes=()=>[pane[f.preferred]()?.[f.id]()??null,pane[f.visible]()?.[f.id]()??null];
  try{
   for(const scale of [null,'overlay-first','left','right']){
    if(scale){
     const next=chart.addSeries(LineSeries,{priceScaleId:scale},slot);
     series.push(next);sources.push(next[f.source]);
    }
    for(const primary of ['left','right'])for(const left of [true,false])for(const right of [true,false]){
     chart.applyOptions({defaultVisiblePriceScaleId:primary,leftPriceScale:{visible:left},rightPriceScale:{visible:right}});
     log.push(axes());
    }
   }
   for(const order of [2,0,-9,1.7,Infinity,NaN]){
    pane[f.order](sources[1],order);
    const base=pane[f.sorted]();
    for(const enabled of [true,false])for(const source of [...sources,undefined,{}]){
     chart.applyOptions({hoveredSeriesOnTop:enabled});
     model[f.hovered]=()=>({[f.owner]:source});
     const render=pane[f.render]();
     log.push([ids(base),ids(render),base===render,render===pane[f.render](),ids(api.getSeries().map(s=>s[f.source]))]);
    }
   }
   for(const [i,z] of [[0,2],[1,0],[2,2]])sources[i][f.rank](z);
   pane[f.invalidate]();log.push(ids(pane[f.sorted]()));
   try{pane[f.order]({},1)}catch(e){log.push(e.message)}
  }finally{
   model[f.hovered]=originalHover;
   series.forEach(s=>chart.removeSeries(s));
   chart.removePane(api.paneIndex());chart.applyOptions(restore);
  }
  return log;
 });
 for(let i=0;i<samples[0].length;i++){
  if(JSON.stringify(samples[0][i])!==JSON.stringify(samples[1][i]))throw Error('pane axis or rendering order '+i+' '+JSON.stringify(samples.map(s=>s[i])));
 }
 return samples[0].length;
}

function checkPaneHover(charts){
 const dev='_private__chartWidget' in charts[0];
 const f=dev?{widget:'_private__chartWidget',panes:'_private__paneWidgets',state:'_private__state',
  hit:'_internal_hitTest',ordered:'_internal_orderedSources',primitive:'_internal_primitiveHitTest',views:'_internal_paneViews',
  renderer:'_internal_renderer',priority:'_internal_priority',distance:'_internal_distance',kind:'_internal_itemType',
  source:'_internal_source',view:'_internal_view',object:'_internal_object',id:'_internal_externalId',data:'_internal_hitTestData',cursor:'_internal_cursorStyle'}:
  {widget:'hv',panes:'nM',state:'Jm',hit:'Qs',ordered:'Dt',primitive:'il',views:'jn',renderer:'Tt',priority:'se',
   distance:'ne',kind:'ee',source:'uu',view:'xu',object:'bu',id:'te',data:'ie',cursor:'gu'};
 const widgets=charts.map(c=>c[f.widget][f.panes][0]);
 let count=0;
 for(const z of ['top','normal','bottom',undefined])for(const owner of [0,1,2])for(const background of [true,false]){
  for(const style of ['point','closer','tie','miss','reenter']){
   const runs=widgets.map(w=>{
    const log=[];
    const src=i=>({id:i,[f.primitive]:(x,y)=>{
      log.push(['primitive',i,x,y]);
      return i!==owner?[]:[{zOrder:z,distance:4,externalId:'behind'},
       {zOrder:z,itemType:'marker',distance:90,externalId:'front',cursorStyle:'grab',isBackground:background}];
    },[f.views]:()=>[0,1,2].map(j=>{
      const value=style==='miss'?null:{[f.priority]:style==='point'&&j===1?2:0,
        [f.distance]:style==='closer'?3-i+j:j===2?NaN:1,[f.kind]:'path',[f.id]:i+'-'+j,[f.data]:j};
      return {id:j,[f.hit]:(x,y)=>{log.push(['view',i,j,x,y]);return j===0?null:value},
       [f.renderer]:()=>({[f.hit]:()=>{log.push(['renderer',i,j]);return value}})};
    })});
    const old=w[f.state],pane=src(0);pane[f.ordered]=()=>[src(1),src(2)];
    if(style==='reenter'){
     const before=pane[f.primitive];
     pane[f.primitive]=(...args)=>{
      const saved=w[f.state];w[f.state]={[f.ordered]:()=>[]};
      try{log.push(['nested',w[f.hit](30,40)])}finally{w[f.state]=saved}
      return before(...args);
     };
    }
    w[f.state]=pane;
    try{
     const hit=w[f.hit](10,20);
     return [log,hit&&[hit[f.source].id,hit[f.view]?.id,hit[f.object][f.id],hit[f.object][f.data],hit[f.kind],hit[f.cursor]]];
    }finally{w[f.state]=old}
   });
   if(JSON.stringify(runs[0])!==JSON.stringify(runs[1]))throw Error('pane hit '+JSON.stringify([z,owner,background,style,runs]));
   count++;
  }
 }
 return count;
}

async function checkWidgetLifecycle(charts,plotGeometryForCapture){
 const dev='_private__chartWidget' in charts[0],widgets=charts.map(c=>c[dev?'_private__chartWidget':'hv']);
 const f=dev?{traverse:'_private__traverseLayout',panes:'_private__paneWidgets',seps:'_private__paneSeparators',
  leftVisible:'_private__isLeftAxisVisible',rightVisible:'_private__isRightAxisVisible',options:'_private__options',
  left:'_internal_leftPriceAxisWidget',right:'_internal_rightPriceAxisWidget',time:'_private__timeAxisWidget',leftStub:'_internal_leftStub',rightStub:'_internal_rightStub',
  bitmap:'_internal_getBitmapSize',draw:'_internal_drawBitmap',click:'_internal_clicked',double:'_internal_dblClicked',fire:'_internal_fire'}:
  {traverse:'RM',panes:'nM',seps:'sM',leftVisible:'IM',rightVisible:'VM',options:'yn',left:'yw',right:'Pw',time:'vM',leftStub:'$w',rightStub:'jw',bitmap:'vv',draw:'mv',click:'mw',double:'ww',fire:'p'};
 let checks=0;
 const equal=(tag,a,b)=>{if(JSON.stringify(a)!==JSON.stringify(b))throw Error('pane lifecycle '+tag+' '+JSON.stringify([a,b]));checks++};
 const paneEvents=[[],[]];
 charts.forEach((c,i)=>{
  c.subscribeClick(e=>paneEvents[i].push(['click',e.paneIndex,e.point]));
  c.subscribeDblClick(e=>paneEvents[i].push(['double',e.paneIndex,e.point]));
 });
 for(const [count,resize,time,swap] of [[4,true,true,false],[4,false,false,true],[2,false,true,false],[5,true,false,true],[1,true,true,false],[3,true,true,false],[1,true,true,false]]){
  charts.forEach(c=>{
   while(c.panes().length<count)c.addPane(true);
   while(c.panes().length>count)c.removePane(c.panes().length-1);
   if(swap)c.swapPanes(0,count-1);
   c.applyOptions({timeScale:{visible:time},layout:{panes:{enableResize:resize,separatorColor:'#abc',separatorHoverColor:'#f0a'}}});
  });
  await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)));
  const state=charts.map((c,i)=>{
   const rows=[...c.chartElement().querySelectorAll('table > tr,table > tbody > tr')];
   const result=rows.map(n=>[n.children.length,n.style.height,n.style.display,n.querySelector('td[colspan]')?.style.background||'',n.querySelectorAll('td[colspan] div').length]);
   for(const pane of widgets[i][f.panes]){
    for(const type of [f.click,f.double])pane[type]()[f.fire](null,{x:7,y:19},undefined);
   }
   return result;
  });
  equal('rows',[...state[0]],[...state[1]]);equal('subscriptions',paneEvents[0],paneEvents[1]);
 }
 // Capture surfaces have independent bitmap heights. Record the exact calls and flags,
 // including the second width read, separator positions and nested screenshot restoration.
 for(const n of [1,2,5])for(const left of [false,true])for(const right of [false,true])for(const time of [false,true])for(const top of [null,false,true]){
  const results=widgets.map((host,impl)=>{
   const log=[];let nested=false,reads=0;
   const fake=Object.create(host);
   const invoke=(ctx,layer)=>impl===0?host[f.traverse].call(fake,ctx,layer):fake[f.traverse](ctx,layer);
   if(impl===1)installChartCapture(fake,plotGeometryForCapture,dev);
   const surface=(id,index)=>({
    [f.bitmap](){log.push(['read',id,index]);return {width:19+ ++reads*.25,height:2+index*.75+id.length}},
    [f.draw](_ctx,x,y,...extra){
     log.push(['draw',id,index,x,y,...extra]);
     if(!nested&&id==='pane'&&index===0){nested=true;log.push(['nested',invoke(null,undefined)]);}
    },
   });
   fake[f.leftVisible]=()=>left;fake[f.rightVisible]=()=>right;
   fake[f.options]={timeScale:{visible:time}};fake[f.panes]=[];fake[f.seps]=[];
   for(let i=0;i<n;i++){
    fake[f.panes].push({...surface('pane',i),[f.left]:()=>surface('left',i),[f.right]:()=>surface('right',i)});
    if(i+1<n)fake[f.seps].push(surface('separator',i));
   }
   fake[f.time]={...surface('time',0),[f.leftStub]:()=>surface('leftStub',0),[f.rightStub]:()=>surface('rightStub',0)};
   const size=invoke(top===null?null:{},top);
   return {size,log};
  });
  equal('bitmap '+[n,left,right,time,top],results[0],results[1]);
 }
 return checks;
}

async function checkTimeline(module,geometry){
 const parents=[0,1].map(()=>document.body.appendChild(document.createElement('div')));
 const options={width:512,height:160,layout:{attributionLogo:false}};
 const charts=[createChart(parents[0],options),createMarketChart(parents[1],module,options)];
 const scales=charts.map(c=>c.timeScale()),main=charts.map(c=>c.addSeries(LineSeries));
 const overlay=charts.map(c=>c.addSeries(LineSeries));
 const begin=1704067200,day=86400,t=i=>begin+i*day;
 const dev='_private__dataLayer' in charts[0];
 const layerField=dev?'_private__dataLayer':'ub';
 if(Object.getPrototypeOf(charts[1][layerField])===Object.getPrototypeOf(charts[0][layerField]))throw Error('V2 still uses the upstream data layer');
 const field=(name,prod)=>dev?'_internal_'+name:prod;
 const send=dev?'_private__sendUpdateToChart':'gb';
 const messages=[[],[]], originalSend=charts.map(c=>c[send]);
 charts.forEach((chart,i)=>{
  const sources=[main[i],overlay[i]].map(s=>s[dev?'_internal__series':'ae']);
  const accept=chart[send];
  chart[send]=function(update){
   const timeline=update[field('timeScale','Et')];
   const rows=[...update[field('series','Y_')]].map(([source,r])=>[
    sources.indexOf(source),r[field('data','ue')].map(row=>row[field('index','$n')]),r[field('info','bg')],
   ]);
   messages[i].push([timeline[field('baseIndex','Dc')],timeline[field('firstChangedPointIndex','xg')],
    timeline[field('points','Sg')]?.map(point=>point.originalTime),rows]);
   return accept.call(chart,update);
  };
 });
 const probes=[...Array.from({length:15},(_,i)=>t(i-2)),t(1)+1,t(3)-1,t(6)+day/2,
  '2024-01-03',{year:2024,month:1,day:8}];
 const steps=[
  ['empty',()=>{}],
  ['whitespace-only initial series',i=>main[i].setData([{time:t(1)},{time:t(4)}])],
  ['clear whitespace-only history',i=>main[i].setData([])],
  ['main bars',i=>main[i].setData([{time:t(2),value:5},{time:t(5),value:8}])],
  ['other series and whitespace',i=>overlay[i].setData([{time:t(3),value:4},{time:t(4)},{time:t(6),value:7}])],
  ['prepend history',i=>main[i].setData([{time:t(0),value:3},{time:t(2),value:5},{time:t(5),value:8}])],
  ['append whitespace',i=>overlay[i].update({time:t(8)})],
  ['replace whitespace',i=>overlay[i].update({time:t(8),value:10})],
  ['historical correction',i=>main[i].update({time:t(2),value:17},true)],
  ['overlap two histories',i=>overlay[i].setData([0,1,2,3,5,7,8,9].map(n=>({time:t(n),value:n+10})))],
  ['pop shared and interior slots',i=>overlay[i].pop(6)],
  ['insert after an interior removal',i=>main[i].update({time:t(6),value:16})],
  ['replace entire history at identical times',i=>main[i].setData([0,2,5,6].map(n=>({time:t(n),value:n+8})))],
  ['extension with a carried prefix',i=>main[i].setData([0,2,5,6,7,8,9].map(n=>({time:t(n),value:n+10})))],
  ['shrink to a common prefix',i=>main[i].setData([0,2,5].map(n=>({time:t(n),value:n+11})))],
  ['pop a fractional count',i=>main[i].pop(1.75)],
  ['pop zero',i=>main[i].pop(0)],
  ['pop through oldest shared time',i=>main[i].pop(99)],
  ['pop from empty series',i=>main[i].pop()],
  ['append after empty series',i=>main[i].update({time:t(4),value:11})],
  ['drop extra timestamps',i=>charts[i].removeSeries(overlay[i])],
  ['clear all points',i=>main[i].setData([])],
  ['business day originals',i=>main[i].setData([{time:{year:2024,month:1,day:3},value:4},
    {time:{year:2024,month:1,day:8},value:8}])],
  ['string day originals',i=>main[i].setData([{time:'2024-01-04',value:1},{time:'2024-01-06',value:6}])],
 ];
 try{
  for(const [name,change] of steps){
   messages.forEach(log=>log.length=0);
   const changed=charts.map((_,i)=>change(i));
   if(JSON.stringify(messages[0])!==JSON.stringify(messages[1]))throw Error('series update message '+name+' '+JSON.stringify(messages));
   if(Array.isArray(changed[0])&&JSON.stringify(changed[0])!==JSON.stringify(changed[1]))throw Error('popped rows '+name);
   for(let index=-1;index<=12;index++)for(const direction of [-1,0,1]){
    const values=main.map(s=>s.dataByIndex(index,direction));
    if(JSON.stringify(values[0])!==JSON.stringify(values[1]))throw Error('reindexed rows '+name+' '+index);
   }
   scales.forEach(s=>s.setVisibleLogicalRange({from:-2,to:10}));
   await new Promise(resolve=>requestAnimationFrame(resolve));
   for(const index of [-10.5,-4,-1,0,1.25,2,7,9,10,12,1000000000]){
    const [a,b]=scales.map(scale=>scale.logicalToCoordinate(index));
    if(!Object.is(a,b))throw Error('timeline coordinate '+name+' '+JSON.stringify({index,a,b}));
   }
   for(const time of probes)for(const nearest of [undefined,false,true]){
    const a=scales[0].timeToIndex(time,nearest),b=scales[1].timeToIndex(time,nearest);
    if(a!==b)throw Error('timeline '+name+' '+JSON.stringify({time,nearest,a,b}));
   }
   for(let x=-5;x<512;x+=3.5){
    const a=scales[0].coordinateToTime(x),b=timeAtX(geometry,scales[1],x);
    if(JSON.stringify(a)!==JSON.stringify(b))throw Error('timeline pointer '+name+' '+JSON.stringify({x,a,b}));
   }
  }
  charts.forEach((c,i)=>{c[send]=originalSend[i]});
  return steps.length*2+checkTimeScaleApi(module)+await checkTimeWindow(module)+checkCrosshairPosition(charts)+await checkFrameUpdates(charts)+await checkFrameDispatch(charts)+await checkPaneTracking(charts)+await checkPaneMomentum(charts)+checkSeriesCommit(module)+checkSeriesInputs(charts)+await checkBulkSeries(charts)+await checkTimeBounds(charts,main)+checkSeriesFormatters(charts)+await checkAxisFormatters(charts)+checkScaleLabels(charts)+checkSeriesRanges(charts)+checkSeriesStorage(charts)+await checkPriceGestures(charts)+await checkAutoScale(charts)+checkPublicPaneApi(charts)+checkPaneMembership(charts)+checkPaneSourceOrder(charts)+checkPaneHover(charts)+await checkWidgetLifecycle(charts,geometry);
 }finally{charts.forEach(c=>c.remove());parents.forEach(el=>el.remove())}
}

function checkChartListeners(module){
 const hosts=[document.createElement('div'),document.createElement('div')];
 hosts.forEach(h=>document.body.append(h));
 const charts=[createChart(hosts[0],{width:240,height:120}),createMarketChart(hosts[1],module,{width:240,height:120})];
 const dev='_private__chartWidget' in charts[0];
 const f=dev?{sub:'_internal_subscribe',unsub:'_internal_unsubscribe',all:'_internal_unsubscribeAll',fire:'_internal_fire',has:'_internal_hasListeners',drop:'_internal_destroy',cb:'_internal_callback',once:'_internal_singleshot'}:
  {sub:'i',unsub:'_',all:'u',fire:'p',has:'v',drop:'m',cb:'h',once:'o'};
 const channels=dev?['_private__clickedDelegate','_private__dblClickedDelegate','_private__crosshairMovedDelegate','_private__timeRangeChanged','_private__logicalRangeChanged','_private__sizeChanged']:['lb','ob','_b','nb','Qu','Nw'];
 let count=0;
 try {
  for(const [n,key] of channels.entries()){
   function exercise(chart){
    const host=n<3?chart:chart.timeScale(),d=host[key],out=[],events=[],owner={};
    const snap=()=>out.push([d[f.has](),events.splice(0)]);
    const log=name=>function(...args){events.push([name,arguments.length,this[f.cb] instanceof Function,...args])};
    const a=log('a'),b=log('b'),extra=log('extra');
    const nested=function(v){
      events.push(['nested',v]);
      d[f.unsub](a);
      d[f.sub](extra,owner,false);
      d[f.fire]('inner');
    };
    d[f.sub](nested,null,true);
    d[f.sub](a,owner,false);d[f.sub](a,owner,false);d[f.sub](b,null,false);
    d[f.fire]('outer',2,3);snap();
    d[f.all](owner);d[f.fire]('after');snap();
    let original;
    function mutate(){original=this;this[f.cb]=extra;this[f.once]=true}
    d[f.sub](mutate,owner);d[f.fire]('expose');snap();
    d[f.unsub](mutate);d[f.fire]('modified');snap();
    d[f.fire]('no repeat');snap();
    d[f.sub](function(){throw Error('fixture')},owner,true);
    try{d[f.fire]('error')}catch(e){events.push(e.message)}snap();
    d[f.fire]('recovered');snap();
    d[f.drop]();snap();
    d[f.sub](a);d[f.sub](a);d[f.unsub](a);d[f.fire]('one duplicate');snap();
    d[f.all](undefined);snap();
    if(!original)throw Error('missing listener receiver');
    return out;
   }
   const ref=exercise(charts[0]),current=exercise(charts[1]);
   if(JSON.stringify(ref)!==JSON.stringify(current))throw Error('subscription replay '+key+' '+JSON.stringify([ref,current]));
   count+=ref.length;
  }
 }finally{charts.forEach(c=>c.remove());hosts.forEach(h=>h.remove())}
 return count;
}

function checkTextMeasurements(module) {
 const elements=[0,1].map(()=>document.body.appendChild(document.createElement('div')));
 const charts=[createChart(elements[0],{width:300,height:120}),createMarketChart(elements[1],module,{width:300,height:120})];
 const hosts=charts.map((chart,index)=>{
  const api=chart.timeScale(),dev='_private__timeAxisWidget' in api;
  const widget=dev?api._private__timeAxisWidget:api.vM;
  const opts=dev?widget._private__getRendererOptions():widget.Gw();
  const cache=[dev?widget._private__widthCache:widget.rm,dev?opts._internal_widthCache:opts.Qi];
  const reset=dev?'_internal_reset':'Os',measure=dev?'_internal_measureText':'Ii',mid=dev?'_internal_yMidCorrection':'Di';
  if(index && cache.some(c=>!Object.hasOwn(c,reset))) throw Error('native axis cache not installed');
  const events=[];
  let onMeasure, serial=0;
  const ctx={
   save(){events.push('save')},set textBaseline(v){events.push(v)},restore(){events.push('restore')},
   measureText(text){
    events.push(text);
    const action=onMeasure;onMeasure=null;
    if(action)action();
    serial++;
    return {width:text==='zero'?0:serial,actualBoundingBoxAscent:text==='missing'?undefined:serial/2,actualBoundingBoxDescent:text==='missing'?NaN:serial/3};
   }
  };
  return {reset(i){cache[i][reset]()},width(i,text,re){return cache[i][measure](ctx,text,re)},
   mid(i,text,re){return cache[i][mid](ctx,text,re)},events(){return events.splice(0)},next(f){onMeasure=f}};
 });
 let count=0;
 const compare=fn=>{
  function run(h){try{return [fn(h),h.events()]}catch(e){return [String(e),h.events()]}}
  const [a,b]=hosts.map(run);
  if(JSON.stringify(a)!==JSON.stringify(b))throw Error('axis text measurements '+JSON.stringify([a,b]));
  count++;
 };
 try {
  for(const [i,size] of [5,50].entries()){
   compare(h=>h.reset(i));
   for(const text of ['','zero','zero','missing','12.95','18.74','价位😀','\ud800','\ud801','�']) {
    compare(h=>h.width(i,text));compare(h=>h.mid(i,text));
   }
   compare(h=>h.width(i,'2a-2a',/a/g)); compare(h=>h.width(i,'2a-2a',/a/));
   const key=j=>'padding:'+String.fromCharCode(96+j);
   for(let j=0;j<size+2;j++)compare(h=>h.width(i,key(j)));
   for(const j of [0,1,size,size+1])compare(h=>h.mid(i,key(j)));
   compare(h=>{h.next(()=>{throw Error('measure interrupted')});return h.width(i,'throw')});
   compare(h=>h.width(i,'throw'));
   compare(h=>{h.next(()=>h.width(i,'nested'));return h.width(i,'nested')});
   compare(h=>h.width(i,'nested'));
   compare(h=>{h.next(()=>h.reset(i));return h.width(i,'reset while measuring')});
   compare(h=>h.mid(i,'reset while measuring'));
   compare(h=>h.reset(i)); compare(h=>h.mid(i,'nested'));
  }
 } finally {charts.forEach(c=>c.remove());elements.forEach(e=>e.remove())}
 return count;
}

function checkTimeLabelCache(module){
 const containers=[0,1].map(()=>document.body.appendChild(document.createElement('div')));
 const charts=[createChart(containers[0],{width:300,height:120}),createMarketChart(containers[1],module,{width:300,height:120})];
 const hosts=charts.map(chart=>{
  const api=chart.timeScale(),dev='_private__timeScale' in api;
  const scale=dev?api._private__timeScale:api.ia,axis=dev?scale._private__horzScaleBehavior:scale.Pu;
  const clear=()=>dev?scale._private__invalidateTickMarks():scale.vc();
  let calls=0, action=null;
  chart.applyOptions({timeScale:{timeVisible:true,tickMarkFormatter(original,type,locale){
   const n=++calls;
   const f=action;action=null;
   if(f)f();
   return locale+'|'+JSON.stringify(original)+'|'+type+'|'+n;
  }}});
  function format(time,weight,original=time){
   const mark={time:axis.convertHorzItemToInternal(time),originalTime:original,index:0,weight};
   return dev?scale._private__formatLabel(mark):scale.Fc(mark);
  }
  return {format,clear,calls:()=>calls,action(f){action=f}};
 });
 let comparisons=0;
 function compare(run){
  function capture(host){
   try{return [run(host),host.calls()]}catch(e){return [String(e),host.calls()]}
  }
  const a=capture(hosts[0]),b=capture(hosts[1]);
  if(JSON.stringify(a)!==JSON.stringify(b))throw Error('time label cache '+JSON.stringify([a,b]));
  comparisons++;
 }
 try{
  for(const weight of [10,50,70]){
   for(let i=0;i<52;i++)compare(h=>h.format(1700000000+i,weight));
   for(const i of [2,50,51,2,0,1,2,35,51])compare(h=>h.format(1700000000+i,weight,'new original'));
  }
  for(const stamp of [0,-0,0.0001,0.5,8640000000001,8640000000002])
   compare(h=>h.format(stamp,20,Math.sign(stamp)));
  for(const day of ['2024-02-29',{year:2024,month:2,day:29},1709164800])
   compare(h=>h.format(day,60));
  compare(h=>{h.action(()=>{throw Error('formatter interrupted')});return h.format(200,10)});
  compare(h=>h.format(200,10));
  compare(h=>{h.action(()=>h.format(202,10));return h.format(202,10)});
  compare(h=>h.format(202,10));
  compare(h=>{h.action(()=>{h.clear();h.format(203,10)});return h.format(203,10)});
  compare(h=>h.format(203,10));
  for(const h of hosts)h.clear();
  compare(h=>h.format(203,10));
 }finally{charts.forEach(c=>c.remove());containers.forEach(c=>c.remove())}
 return comparisons;
}

function checkTickRegistries(module) {
 const containers = [0,1].map(()=>document.body.appendChild(document.createElement('div')));
 const options = {width:300,height:180,timeScale:{uniformDistribution:true}};
 const charts = [createChart(containers[0], options), createMarketChart(containers[1],module,options)];
 const hosts = charts.map(chart=>{
  const api=chart.timeScale(),dev='_private__timeScale' in api;
  const ticks=dev?api._private__timeScale._private__tickMarks:api.ia.Ku;
  return {set:(p,i)=>dev?ticks._internal_setTimeScalePoints(p,i):ticks.Au(p,i),
   uniform:v=>dev?ticks._internal_setUniformDistribution(v):ticks.Eu(v),
   build:(...args)=>dev?ticks._internal_build(...args):ticks.zu(...args)};
 });
 let count=0, points=[], previous=[null,null], retained=[new Map(),new Map()];
 try {
  for (const [first,length] of [[0,0],[0,1],[1,40],[1,62],[19,24],[24,51],[12,12],[0,75],[0,0]]) {
   points=points.slice(0,first);
   for(let i=first;i<length;i++)points.push({time:{n:i},originalTime:{original:i},
    timeWeight:[10,20,30,50,60,70,0][(i*19+length)%7]});
   hosts.forEach(h=>h.set(points,first));
   const now=hosts.map(h=>h.build(1,1,false,new Map(),0));
   for(let h=0;h<2;h++){
    if(now[h].length!==length)throw Error('time mark registry lost rows');
    for(const mark of now[h]){
     if(mark.time!==points[mark.index].time||mark.originalTime!==points[mark.index].originalTime)throw Error('time mark object identity');
     if(mark.index<first && retained[h].get(mark.index)!==mark)throw Error('time mark prefix replaced');
    }
    retained[h]=new Map(now[h].map(m=>[m.index,m]));
   }
   for(const uniform of [false,true]){
    hosts.forEach(h=>h.uniform(uniform));
    for(const check of [false,true]){
     const present=new Map(points.flatMap((_,i)=>i%3===1?[]:[[i,false]]));
     for(const [spacing,width,revision] of [[1,1,0],[2,5,2],[2,5.8,2],[2,5.8,3],[1,18,3],[0,20,3]]){
      const result=hosts.map(h=>h.build(spacing,width,check,present,revision));
      if(JSON.stringify(result[0])!==JSON.stringify(result[1]))throw Error('time mark selection differs');
      if((previous[0]===result[0])!==(previous[1]===result[1]))throw Error('time mark cache invalidation differs');
      previous=result;
      count++;
     }
    }
   }
  }
 }finally{charts.forEach(c=>c.remove());containers.forEach(c=>c.remove())}
 return count;
}

function checkSeriesStyles(charts){
 const dev='_private__convertMouseParams' in charts[0];
 const [seriesKey,colorerKey,styleKey,valueKey]=dev
  ?['_internal__series','_internal_barColorer','_internal_barStyle','_internal_value']:['ae','Sa','Sh','Wt'];
 const rowKeys=['color','borderColor','wickColor','lineColor','topColor','bottomColor','topLineColor',
  'bottomLineColor','topFillColor1','topFillColor2','bottomFillColor1','bottomFillColor2'];
 const keys=dev?rowKeys.map(k=>'_internal_'+k):['R','Ht','hh','vt','ah','oh','_h','uh','dh','fh','ph','mh'];
 const options=Object.fromEntries([...rowKeys,'upColor','downColor','borderUpColor','borderDownColor',
  'wickUpColor','wickDownColor'].map((k,i)=>[k,'#'+(i+130).toString(16).padStart(6,'1')]));
 let count=0;
 for(const type of [LineSeries,HistogramSeries,BarSeries,CandlestickSeries,AreaSeries,BaselineSeries,null]){
  const pair=charts.map(c=>type?c.addSeries(type):c.addCustomSeries({
   defaultOptions:()=>customSeriesDefaultOptions,priceValueBuilder:r=>[r.close],isWhitespace:r=>r.close===undefined,
   update(){},renderer:()=>({draw(){}}),
  }));
  try{
   pair.forEach(s=>s.setData([{time:100,open:10,close:9,low:8,high:12,value:9},{time:101,open:10,close:10,low:8,high:12,value:10}]));
   const colorers=pair.map(s=>s[seriesKey][colorerKey]());
   const compare=(name,fn)=>{
    const outputs=colorers.map(c=>{
     try{return ['style',Object.entries(fn(c))]}catch(e){return ['error',e.name,e.message]}
    });
    if(JSON.stringify(outputs[0])!==JSON.stringify(outputs[1]))throw Error('series style '+[type?.type,name]+JSON.stringify(outputs));
    count++;
   };
   for(const base of [8,10,12]){
    pair.forEach(s=>s.applyOptions({...options,baseValue:{type:'price',price:base}}));
    for(const i of [-1,0,1,2])compare('lookup '+i,c=>c[styleKey](i));
    for(const price of [8,10,12,NaN])for(const fill of [undefined,null,'','#de0044','mixed']){
     const row={[valueKey]:[10,15,5,price]};
     keys.forEach((key,i)=>{if(fill!==undefined)row[key]=fill==='mixed'?(i%2?null:'#6600bb'):fill});
     compare([base,price,fill],c=>c[styleKey](-20,{[valueKey]:row}));
    }
    for(const value of [null,{[valueKey]:[undefined,1,1,1]},{[valueKey]:[1,1,1,null]}])
     compare('incomplete row',c=>c[styleKey](0,{[valueKey]:value}));
   }
  }finally{pair.forEach((s,i)=>charts[i].removeSeries(s))}
 }
 return count;
}

function checkSeriesPriceValues(charts){
 const dev='_private__convertMouseParams' in charts[0];
 const f=dev?{source:'_internal__series',model:'_internal_model',time:'_internal_timeScale',scale:'_internal_priceScale',
  empty:'_internal_isEmpty',range:'_internal_visibleStrictRange',left:'_internal_left',right:'_internal_right',first:'_internal_firstValue',
  bar:'_internal_firstBar',last:'_internal_lastValueData',coord:'_internal_priceToCoordinate',format:'_internal_formatPrice',
  absolute:'_internal_formatPriceAbsolute',percent:'_internal_formatPricePercentage'}:
  {source:'ae',model:'Qt',time:'Et',scale:'Ft',empty:'Zi',range:'Ee',left:'Na',right:'bi',first:'Lt',bar:'za',last:'Ae',
   coord:'Nt',format:'Ji',absolute:'xa',percent:'Ca'};
 let count=0;
 const anchor=charts.map(c=>c.addSeries(LineSeries));
 anchor.forEach(s=>s.setData(Array.from({length:12},(_,i)=>({time:100+i,value:i+1}))));
 try{
  for(const type of [LineSeries,HistogramSeries,BarSeries,CandlestickSeries,AreaSeries,BaselineSeries,null]){
   const pair=charts.map(c=>type?c.addSeries(type):c.addCustomSeries({
    defaultOptions:()=>customSeriesDefaultOptions,priceValueBuilder:r=>[r.close],isWhitespace:r=>r.close===undefined,
    update(){},renderer:()=>({draw(){}}),
   }));
   try{
    for(const input of [[],[1],[2,6,9]]){
     pair.forEach(s=>s.setData(input.map((n,i)=>({time:100+n,open:8,high:13,low:5,close:i+7,value:i+7,
      ...(i%2?{color:'#e75268',lineColor:'#e75268'}:{})}))));
     for(const bounds of [null,[-9,-2],[-1,2],[1,1],[3,5],[6,6],[6,12],[10,14]])for(const empty of [0,1,2]){
      const snapshots=pair.map((series,i)=>{
       const source=series[f.source],model=source[f.model],scale=source[f.scale],calls=[];
       const range=bounds&&{[f.left]:()=>bounds[0],[f.right]:()=>bounds[1]};
       const time={[f.range]:()=>range,[f.empty]:()=>empty===1};
       const format=name=>(...args)=>{calls.push([name,...args]);return name+':'+args.join(',')};
       source[f.model]=()=>({[f.time]:()=>time});
       source[f.scale]=()=>({[f.empty]:()=>empty===2,[f.coord]:format('y'),[f.format]:format('price'),
        [f.absolute]:format('absolute'),[f.percent]:format('percent')});
       try{
        const bar=source[f.bar](),first=source[f.first](),key=t=>charts[i].horzBehaviour().key(t);
        const value=dev?'_internal_value':'Wt';
        const stamp=bar?.[dev?'_internal_time':'wt'], base=first?.[dev?'_internal_timePoint':'Oa'];
        return [bar&&[bar[dev?'_internal_index':'$n'],bar[value],key(stamp)],first&&[first[value],key(base),stamp===base],
         source[f.last](true),source[f.last](false),calls];
       }
       finally{source[f.model]=model;source[f.scale]=scale}
      });
      if(JSON.stringify(snapshots[0])!==JSON.stringify(snapshots[1]))throw Error('series prices '+[type?.type,input,bounds,empty]+JSON.stringify(snapshots));
      count++;
     }
    }
   }finally{pair.forEach((s,i)=>charts[i].removeSeries(s))}
  }
 }finally{anchor.forEach((s,i)=>charts[i].removeSeries(s))}
 return count;
}

function checkHorizontalLines(charts){
 const dev='_private__convertMouseParams' in charts[0];
 const f=dev?{series:'_internal__series',base:'_private__baseHorizontalLineView',last:'_private__priceLineView',
  line:'_internal_priceLine',view:'_internal_paneView',renderer:'_internal__lineRenderer',data:'_private__data',
  draw:'_internal__drawImpl',hit:'_internal_hitTest',show:'_internal_visible',y:'_internal_y',width:'_internal_lineWidth',
  style:'_internal_lineStyle',id:'_internal_externalId',color:'_internal_color',ref:'_internal_hitTestData',dist:'_internal_distance',
  kind:'_internal_itemType',priority:'_internal_priority',coord:'_internal_yCoord'}:
  {series:'ae',base:'_a',last:'dr',line:'Yg',view:'wr',renderer:'he',data:'qt',draw:'et',hit:'Qs',show:'It',y:'ut',width:'ct',
  style:'Gt',id:'te',color:'R',ref:'ie',dist:'ne',kind:'ee',priority:'se',coord:'ur'};
 const pairs=charts.map(c=>{
  const series=c.addSeries(LineSeries);const source=series[f.series];
  const line=series.createPriceLine({price:42,id:'fixture',title:'昨收'});
  const model=line[f.line]();
  return {series,line,model,renderers:[source[f.base][f.renderer],source[f.last][f.renderer],model[f.view]()[f.renderer]]};
 });
 let checks=0;
 function compare(name,fn){
  const result=pairs.map((p,i)=>fn(p,i));
  if(JSON.stringify(result[0])!==JSON.stringify(result[1]))throw Error('horizontal line '+name+' '+JSON.stringify(result));
  checks++;
 }
 try{
  compare('empty',p=>p.model[f.coord]());
  for(const p of pairs)p.series.setData([{time:100,value:40},{time:200,value:44}]);
  for(const price of [40,42,85]){pairs.forEach(p=>p.line.applyOptions({price}));compare('coordinate',p=>p.model[f.coord]())}
  for(let r=0;r<3;r++)for(const y of [-4,-.5,0.5,12.3,40,41])for(const width of [0,.5,1,2,3])for(let style=0;style<=4;style++){
   compare([r,y,width,style],p=>{
    const renderer=p.renderers[r], data=renderer[f.data],original={...data};
    Object.assign(data,{[f.y]:y,[f.width]:width,[f.style]:style,[f.show]:true,[f.id]:'id',[f.color]:'#636'});
    try{
     const hits=[-7-width-.01,-7-width,0,7+width,7+width+.01].map(delta=>{
      const h=renderer[f.hit](200,y+delta);
      return h&&[h[f.ref]===data,h[f.dist],h[f.priority],h[f.kind],h[f.id]];
     });
     const strokes=[];
     for(const ratio of [1,1.5,2]){
      const log=[];let lw=1.5;
      const ctx={get lineWidth(){return lw},set lineWidth(n){if(n>0&&Number.isFinite(n))lw=n;log.push(['width',n])},
       setLineDash(v){log.push(['dash',v])},beginPath(){log.push(['begin'])},moveTo(x,y){log.push(['move',x,y])},
       lineTo(x,y){log.push(['line',x,y])},stroke(){log.push(['stroke',this.lineCap,this.strokeStyle])}};
      renderer[f.draw]({context:ctx,bitmapSize:{width:111,height:40},horizontalPixelRatio:ratio,verticalPixelRatio:ratio});
      strokes.push(log);
     }
     data[f.show]=false;
     return [hits,strokes,renderer[f.hit](0,y)];
    }finally{for(const k of Object.keys(data))if(!(k in original))delete data[k];Object.assign(data,original)}
   });
  }
 }finally{pairs.forEach((p,i)=>{p.series.removePriceLine(p.line);charts[i].removeSeries(p.series)})}
 return checks;
}

function checkPublicMouseEvents(module){
 const view={width:320,height:200,layout:{attributionLogo:false}};
 const charts=[createChart(document.body.appendChild(document.createElement('div')),view),
              createMarketChart(document.body.appendChild(document.createElement('div')),module,view)];
 const dev='_private__convertMouseParams' in charts[0];
 const f=dev?{convert:'_private__convertMouseParams',source:'_internal__series',rows:'_internal_seriesData',values:'_internal_value',
   time:'_internal_originalTime',index:'_internal_index',point:'_internal_point',pane:'_internal_paneIndex',hover:'_internal_hoveredSeries',
   info:'_internal_hoveredInfo',type:'_internal_type',sourceKind:'_internal_sourceKind',objectKind:'_internal_objectKind',
   item:'_internal_series',id:'_internal_objectId',object:'_internal_hoveredObject',event:'_internal_touchMouseEventData',data:'_internal_data',
   custom:'_internal_customValues',color:'_internal_color'}:
  {convert:'fb',source:'ae',rows:'QM',values:'Wt',time:'Qr',index:'$n',point:'JM',pane:'XM',hover:'jM',info:'YM',type:'ds',
   sourceKind:'KM',objectKind:'GM',item:'Y_',id:'ZM',object:'qM',event:'tg',data:'ue',custom:'ig',color:'R'};
 const types=[LineSeries,HistogramSeries,BarSeries,CandlestickSeries,AreaSeries,BaselineSeries,null];
 const apis=charts.map(c=>types.map(type=>type?c.addSeries(type):c.addCustomSeries({
   defaultOptions:()=>customSeriesDefaultOptions,priceValueBuilder:r=>[r.close],isWhitespace:r=>r.close===undefined,
   update(){},renderer:()=>({draw(){}}),
 })));
 let checks=0;
 const compare=(tag,fn)=>{
  function run(i){try{return ['ok',fn(i)]}catch(e){return ['error',String(e)]}}
  const pair=charts.map((_,i)=>JSON.stringify(run(i)));
  if(pair[0]!==pair[1])throw Error('chart mouse '+tag+' '+JSON.stringify(pair));
  checks++;
 };
 try{
  for(const info of ['absent','known','foreign'])for(const count of [0,1,4,7])for(const hover of [-1,0,6]){
   compare([info,count,hover],i=>{
    const src=apis[i].map(api=>api[f.source]), point={x:2,y:7}, event={shiftKey:true}, time={year:2025,month:1,day:1};
    const raw={[f.rows]:new Map(src.slice(0,count).map((s,n)=>[s,{[f.values]:[11,19,9,13],
     [f.time]:time,[f.custom]:{n},[f.data]:{close:13,tag:'custom'},[f.color]:'#234'}])),
     [f.time]:time,[f.index]:2,[f.pane]:1,[f.point]:point,[f.hover]:src[hover],[f.object]:'marker',[f.event]:event};
    if(info!=='absent')raw[f.info]={[f.type]:'primitive',[f.sourceKind]:'series',[f.objectKind]:'marker',
     [f.item]:info==='foreign'?{}:src[0],[f.id]:'marker',[f.pane]:1};
    const out=charts[i][f.convert](raw), rows=Array.from(out.seriesData,([api,data])=>[apis[i].indexOf(api),data,data.time===time]);
    return [{...out,seriesData:rows,hoveredSeries:apis[i].indexOf(out.hoveredSeries),
      hoveredInfo:out.hoveredInfo&&{...out.hoveredInfo,series:apis[i].indexOf(out.hoveredInfo.series)}},
      out.time===time,out.point===point,out.sourceEvent===event];
   });
  }
  for(const [id,values] of [[0,[]],[6,[]],[2,[1,2,3,4]]]){
   compare('malformed '+id,i=>{
    const source=id===2?{[dev?'_internal_seriesType':'bh']:()=> 'Bar'}:apis[i][id][f.source];
    return charts[i][f.convert]({[f.rows]:new Map([[source,{[f.values]:values,[f.data]:{}}]])});
   });
  }
  for(const time of [0,1,99])for(const api of [0,7]){
   compare('empty or unknown',i=>charts[i].setCrosshairPosition(2,time,apis[i][api]??{}));
  }
 }finally{charts.forEach(c=>{const el=c.chartElement().parentElement;c.remove();el.remove()})}
 return checks;
}

export async function compareCharts() {
  const module=await loadEngine();
  checkTimeWeights(module);
  const view={width:512,height:320,layout:{attributionLogo:false},timeScale:{timeVisible:true,secondsVisible:false}};
  const charts=[createChart(document.body.appendChild(document.createElement('div')),view),
                createMarketChart(document.body.appendChild(document.createElement('div')),module,view)];
  const series=[charts[0].addSeries(CandlestickSeries),addMainCandles(charts[1],module,{})];
  const geometry=createViewport(module);
  let wheelCount=0,panCount=0,pinchCount=0;
  const unbindPinch=bindViewportPinch(charts[1],geometry,()=>{pinchCount++});
  const unbindDrag=bindViewportDrag(charts[1],geometry,()=>{panCount++});
  const unbind=bindViewportWheel(charts[1],geometry,()=>{wheelCount++});
  const background=createSessionBackground(module);
  let times=[];
  let comparisons=checkSeriesStyles(charts)+checkSeriesPriceValues(charts)+checkHorizontalLines(charts)+checkPublicMouseEvents(module)+checkTextMeasurements(module)+checkChartListeners(module)+checkTimeLabelCache(module)+checkTickRegistries(module)+checkMarketCalendar(module)+await checkTimeline(module,geometry);
  function mouse(chart,type,x,y=100,button=0) {
    const canvas=chart.chartElement().querySelectorAll('canvas')[1], box=canvas.getBoundingClientRect();
    canvas.dispatchEvent(new MouseEvent(type,{bubbles:true,cancelable:true,button,buttons:type==='mouseup'?0:1,view:window,clientX:box.left+x,clientY:box.top+y}));
  }
  function touch(chart,type,points,changed=points) {
    const canvas=chart.chartElement().querySelectorAll('canvas')[1],box=canvas.getBoundingClientRect();
    const finger=([identifier,x,y])=>new Touch({identifier,target:canvas,clientX:box.left+x,clientY:box.top+y});
    canvas.dispatchEvent(new TouchEvent(type,{bubbles:true,cancelable:true,view:window,touches:points.map(finger),
      targetTouches:points.map(finger),changedTouches:changed.map(finger)}));
  }
  async function check(name, row, requireGreen=true) {
    document.body.dataset.progress = String(comparisons) + ' ' + name;
    await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
    const [a,b]=charts.map(c=>c.takeScreenshot(true,true));
    if(a.width!==b.width||a.height!==b.height)throw Error(name+' screenshot dimensions differ');
    const pixels=c=>c.getContext('2d').getImageData(0,0,c.width,c.height).data;
    const lhs=pixels(a), rhs=pixels(b);
    let differing=0,ink=0;
    for(let i=0;i<lhs.length;i+=4) {
      if(lhs[i]!==rhs[i] || lhs[i+1]!==rhs[i+1] || lhs[i+2]!==rhs[i+2]) differing++;
      if(lhs[i]===69 && lhs[i+1]===202 && lhs[i+2]===166) ink++;
    }
    const coords=charts.map((c,i)=>[c.timeScale().timeToCoordinate(row.time),series[i].priceToCoordinate(row.close)]);
    if(differing || (requireGreen&&!ink) || coords[0].some((n,i)=>n===null || n!==coords[1][i])) {
      const differencePixels=[];
      for(let i=0;i<lhs.length && differencePixels.length<5;i+=4){
        if(lhs[i]!==rhs[i] || lhs[i+1]!==rhs[i+1] || lhs[i+2]!==rhs[i+2]){
          differencePixels.push([i/4%a.width,Math.floor(i/4/a.width),[...lhs.slice(i,i+3)],[...rhs.slice(i,i+3)]]);
        }
      }
      throw Error(JSON.stringify({name,differing,ink,coords,differencePixels}));
    }
    for(const y of [-12.25,0,1.5,73.375,131.75,258,412]){
      const [reference,actual]=series.map(s=>s.coordinateToPrice(y));
      if(!Object.is(reference,actual))throw Error(name+' coordinateToPrice '+JSON.stringify({y,reference,actual}));
    }
    for(const price of [0,row.open,row.close,row.low,row.high]){
      const [reference,actual]=series.map(s=>s.priceToCoordinate(price));
      if(!Object.is(reference,actual))throw Error(name+' priceToCoordinate '+JSON.stringify({price,reference,actual}));
    }
    const original=charts[0].timeScale(), migrated=charts[1].timeScale();
    for(let x=-15;x<=migrated.width()+15;x+=2.5) {
      if(original.coordinateToLogical(x)!==indexAtX(geometry,migrated,x) ||
         original.coordinateToTime(x)!==timeAtX(geometry,migrated,x)) {
        throw Error(name+' pointer hit differs at '+x);
      }
    }
    comparisons++;
  }
  try {
    for(const step of [300,86400]) {
      const rows=Array.from({length:80},(_,i)=>{
        const open=100+Math.cos(i/6)*3, close=open+(i%3-1)*1.5;
        return {time:1704067200+i*step,open,close,high:Math.max(open,close)+.8,low:Math.min(open,close)-1.2,
                color:close>=open?'#45caa6':'#ed6b7d'};
      });
      const blank={time:rows.at(-1).time+step};
      times=[...rows.map(r=>r.time),blank.time];
      series.forEach(s=>s.setData([...rows,blank]));
      charts.forEach(c=>c.timeScale().fitContent());
      for(const chart of charts)chart.applyOptions({crosshair:{mode:3}});
      const probe=rows[36];
      await check(step+' magnet initial pane',probe);
      // Translucent paints expose a layer-order difference even at identical coordinates.
      const layered=rows.map((r,i)=>({...r,color:i%3?'rgba(27,180,191,.44)':undefined,
        wickColor:i%2?'rgba(224,92,55,.35)':undefined,borderColor:i%3?'rgba(40,100,210,.54)':undefined}));
      series.forEach(s=>s.setData([...layered,blank]));
      for(const span of [54,1100])for(const [wicks,borders] of [[true,true],[true,false],[false,true],[false,false]]){
        charts.forEach(c=>c.timeScale().setVisibleLogicalRange({from:37-span/2,to:37+span/2}));
        series.forEach(s=>s.applyOptions({wickVisible:wicks,borderVisible:borders}));
        await check(step+' layered candles '+[span,wicks,borders],probe,false);
      }
      series.forEach(s=>{s.applyOptions({wickVisible:true,borderVisible:true});s.setData([...rows,blank])});
      charts.forEach(c=>c.timeScale().fitContent());
      for(const key of ['open','high','low','close']){
        charts.forEach((c,i)=>c.setCrosshairPosition(probe[key],probe.time,series[i]));
        await check(step+' OHLC magnet '+key,probe);
      }
      const otherOptions={priceScaleId:'left',priceLineVisible:false,lastValueVisible:false};
      const rivals=[charts[0].addSeries(LineSeries,otherOptions),addIndicatorPlot(charts[1],module,false,otherOptions,0)];
      rivals.forEach(series=>series.setData(rows.map(r=>({time:r.time,value:r.open*10+5}))));
      for(const visible of [true,false]){
        rivals.forEach(series=>series.applyOptions({visible}));
        await new Promise(resolve=>requestAnimationFrame(resolve));
        for(const chart of charts){
          const x=chart.timeScale().timeToCoordinate(probe.time);
          mouse(chart,'mousemove',x,123);
        }
        await check(step+' live mouse OHLC magnet rival visible '+visible,probe);
      }
      charts.forEach((c,i)=>c.removeSeries(rivals[i]));
      charts.forEach(c=>{c.clearCrosshairPosition();c.applyOptions({crosshair:{mode:1}})});
      for(const style of ['solid','border','hollow']) {
        for(const s of series) {
          s.applyOptions({borderVisible:style!=='solid',wickVisible:style!=='border',wickUpColor:'#45caa6',wickDownColor:'#cc6600'});
          s.setData([...rows.map((r,i)=>({...r,color:style==='hollow' && i%4===0?'transparent':r.color})),blank]);
        }
        await check(step+' '+style,rows[37]);
      }
      charts.forEach(c=>c.timeScale().setVisibleLogicalRange({from:16,to:53}));
      await check(step+' zoom',rows[37]);
      const extended=rows.map((r,i)=>({...r,session:['overnight','pre','regular','post'][Math.floor(i/6)%4],session_date:String(Math.floor(i/17))}));
      const underlays=[v1Background(extended),background(extended)];
      series.forEach((s,i)=>s.attachPrimitive(underlays[i]));
      const labels=[v1Extremes(rows),visibleExtremeLabels(rows,geometry)];
      series.forEach((s,i)=>s.attachPrimitive(labels[i]));
      await check(step+' clipped session underlay',rows[37]);
      const projected=[
        t=>referenceTrends.drawingTimeCoordinate(charts[0],t,times,step),
        t=>drawingTimeCoordinate(geometry,charts[1],t,times,step)
      ];
      for(const date of [rows[0].time-step*1.25,rows[37].time+step*.5,blank.time+step*2.5]){
        if(projected[0](date)!==projected[1](date))throw Error('drawing timeline mismatch at '+date);
      }
      const trend={id:'selected',extend:'both',points:[
        {time:rows[46].time+step*.5,price:rows[46].close},{time:rows[25].time,price:rows[25].close}
      ]};
      const rays=[referenceTrends.trendExtension(trend,true,projected[0]),trendExtension(geometry,trend,true,projected[1])];
      series.forEach((s,i)=>s.attachPrimitive(rays[i]));
      for(const extend of ['none','left','right','both']){
        rays.forEach(r=>r.updateDrawing({...trend,extend}));
        await check(step+' selected trend '+extend,rows[37]);
      }
      for(const axis of ['horizontal','vertical']){
        const line={id:'measure',axis,points:[{time:rows[28].time,price:rows[28].close},
          {time:rows[axis==='horizontal'?42:28].time,price:rows[axis==='horizontal'?28:42].close}]};
        for(const format of [t=>String(t),t=>new Date(t*1000).toISOString().repeat(2),t=>new Date(t*1000).toISOString().repeat(5)]){
          const measures=[v1Measure(line,true,projected[0],times,format),measureLine(geometry,line,true,projected[1],times,format)];
          series.forEach((s,i)=>s.attachPrimitive(measures[i]));
          await check(step+' measure '+axis+' date width '+format(line.points[0].time).length,rows[37]);
          measures.forEach(m=>m.update([...line.points].reverse()));
          await check(step+' reversed measure '+axis,rows[37]);
          series.forEach((s,i)=>s.detachPrimitive(measures[i]));
        }
      }
      const horiz=[{id:'support',price:rows[40].close},{id:'overlap',price:rows[40].close}];
      const fib=[{id:'fib',points:trend.points}];
      const measure=[{id:'ruler',axis:'horizontal',points:[trend.points[0],{...trend.points[1],price:trend.points[0].price}]}];
      for(const extend of ['none','left','right','both']){
        const trends=[{...trend,extend}];
        for(let x=-10;x<charts[0].timeScale().width()+10;x+=9)for(let y=0;y<320;y+=7){
          const pt={x,y};
          const a=v1Hit(pt,horiz,trends,fib,p=>series[0].priceToCoordinate(p),projected[0],measure);
          const b=hitTestDrawing(geometry,pt,horiz,trends,fib,p=>series[1].priceToCoordinate(p),projected[1],measure);
          if(a?.id!==b?.id||a?.kind!==b?.kind)throw Error('drawing selection differs at '+[x,y,extend,a?.id,b?.id]);
        }
      }
      const histStyle={color:'#6e9df5',lastValueVisible:true,priceLineVisible:true,title:'Volume'};
      const histograms=[charts[0].addSeries(HistogramSeries,histStyle,1),addIndicatorPlot(charts[1],module,true,histStyle,1)];
      if(histograms[1].seriesType()!=='Custom')throw Error('indicator bars did not reach Rust');
      const volumes=rows.map((r,i)=>i%11===5?{time:r.time}:{time:r.time,value:Math.round(Math.sin(i/4)*24),color:i%3===0?'#ab69cf':undefined});
      histograms.forEach(h=>h.setData(volumes));
      await check(step+' initial two-pane layout',rows[37]);
      const paneState=c=>c.panes().map((p,i)=>[p.getHeight(),p.getStretchFactor(),c.paneSize(i)]);
      const checkPanes=async label=>{
        await check(step+' '+label,rows[37]);
        if(JSON.stringify(paneState(charts[0]))!==JSON.stringify(paneState(charts[1])))throw Error('pane geometry differs: '+label);
      };
      const originalFactors=charts[0].panes().map(p=>p.getStretchFactor());
      charts.forEach(c=>c.addPane(true));
      await checkPanes('add third pane');
      for(const [index,height] of [[1,61.25],[0,127.5],[2,1],[1,2000]]){
        charts.forEach(c=>c.panes()[index].setHeight(height));
        await checkPanes('redistribute pane '+index+' '+height);
      }
      charts.forEach(c=>{
        c.panes().forEach((p,i)=>p.setStretchFactor([2.5,1.25,1][i]));
        c.applyOptions({leftPriceScale:{visible:true,minimumWidth:41},rightPriceScale:{minimumWidth:63},
                        timeScale:{minimumHeight:43},layout:{panes:{enableResize:true}}});
      });
      await checkPanes('unequal pane weights and axis minimums');
      const prior=charts[0].panes()[0].getStretchFactor();
      for(const chart of charts){
        const handle=chart.chartElement().querySelector('td[colspan="3"] div:last-child');
        const rect=handle.getBoundingClientRect();
        for(const [type,offset] of [['mousedown',0],['mousemove',13],['mousemove',29],['mouseup',29]]){
          handle.dispatchEvent(new MouseEvent(type,{bubbles:true,cancelable:true,button:0,buttons:type==='mouseup'?0:1,view:window,
            clientX:rect.left+50,clientY:rect.top+4+offset}));
        }
      }
      await checkPanes('separator drag');
      if(charts[0].panes()[0].getStretchFactor()===prior)throw Error('separator drag did not resize');
      const afterMouse=charts[0].panes()[0].getStretchFactor();
      for(const chart of charts){
        const handle=chart.chartElement().querySelector('td[colspan="3"] div:last-child');
        const rect=handle.getBoundingClientRect();
        for(const [type,offset] of [['touchstart',0],['touchmove',-15],['touchmove',-200],['touchend',-200]]){
          const finger=new Touch({identifier:4,target:handle,clientX:rect.left+50,clientY:rect.top+4+offset,
            pageX:rect.left+50,pageY:rect.top+4+offset});
          const touches=type==='touchend'?[]:[finger];
          handle.dispatchEvent(new TouchEvent(type,{bubbles:true,cancelable:true,view:window,touches,targetTouches:touches,changedTouches:[finger]}));
        }
      }
      await checkPanes('touch separator reaches minimum height');
      if(charts[0].panes()[0].getStretchFactor()===afterMouse)throw Error('touch drag did not resize');
      charts.forEach(c=>{
        c.applyOptions({timeScale:{visible:false}});
        c.resize(458,246,true);
      });
      await checkPanes('chart resize without time axis');
      charts.forEach(c=>{
        c.removePane(2);
        c.panes().forEach((p,i)=>p.setStretchFactor(originalFactors[i]));
        c.applyOptions({timeScale:{visible:true,minimumHeight:0},leftPriceScale:{visible:false,minimumWidth:0},rightPriceScale:{minimumWidth:0}});
        c.resize(view.width,view.height,true);
      });
      await checkPanes('restore chart dimensions');
      for(const [from,to] of [[16,53],[-9.25,94.25],[-68,150],[-260,420]]){
        charts.forEach(c=>c.timeScale().setVisibleLogicalRange({from,to}));
        await check(step+' histogram '+from,rows[37]);
      }
      charts.forEach(c=>c.timeScale().setVisibleLogicalRange({from:16,to:53}));
      histograms.forEach(h=>h.update({time:rows.at(-1).time,value:-50,color:'#579354'}));
      charts.forEach(c=>c.timeScale().scrollToPosition(0,false));
      await check(step+' histogram correction',rows.at(-1));
      for(const sign of [-1,1]){
        histograms.forEach(h=>h.setData(rows.map((r,i)=>({time:r.time,value:sign*(8+i%22)}))));
        charts.forEach(c=>c.timeScale().setVisibleLogicalRange({from:16,to:53}));
        const marker=volumes[37];
        charts.forEach((c,i)=>c.setCrosshairPosition(sign*16,marker.time,histograms[i]));
        await check(step+' histogram one-sided '+sign,rows[37]);
        charts.forEach(c=>c.clearCrosshairPosition());
      }
      charts.forEach(c=>c.applyOptions({crosshair:{mode:3}}));
      for(const price of [0,14,30]){
        charts.forEach((c,i)=>c.setCrosshairPosition(price,rows[37].time,histograms[i]));
        await check(step+' histogram OHLC magnet '+price,rows[37]);
      }
      charts.forEach(c=>{c.clearCrosshairPosition();c.applyOptions({crosshair:{mode:1}})});
      histograms.forEach(h=>h.setData([]));
      await check(step+' empty histogram',rows[37]);
      charts.forEach((c,i)=>c.removeSeries(histograms[i]));
      charts.forEach(c=>c.timeScale().setVisibleLogicalRange({from:16,to:53}));
      await check(step+' histogram pane removed',rows[37]);
      for(const pane of [0,1]){
        const settings={color:'#8170a6',priceLineVisible:false,lastValueVisible:true,lineWidth:2};
        const plots=[charts[0].addSeries(LineSeries,settings,pane),addIndicatorPlot(charts[1],module,false,settings,pane)];
        if(!plots[1].options().lineVisible)throw Error('incorrect line visibility');
        const values=rows.map((r,i)=>i%9===1?{time:r.time}:{time:r.time,value:r.close+Math.sin(i),color:i%11<3?'#0071ba':undefined});
        plots.forEach(p=>p.setData(values));
        for(const [lineType,lineStyle] of [[0,0],[0,2],[1,1],[1,4],[2,0],[2,2]]){
          plots.forEach(p=>p.applyOptions({lineType,lineStyle}));
          await check(step+' colored line '+[pane,lineType,lineStyle],rows[37]);
        }
        for(const settings of [{pointMarkersVisible:true,pointMarkersRadius:3,color:'#ee8d32'},
          {visible:false},{visible:true},{lineVisible:false},{lineVisible:true,pointMarkersVisible:false,lineWidth:3}]){
          plots[0].applyOptions(settings);plots[1].applyOptions(settings);
          await check(step+' capital style '+JSON.stringify(settings),rows[37]);
        }
        const memory=plotGeometry(module);
        memory.line_points(0);memory.line_path(1,1,1,-1,0,0,0,0);
        plots.forEach(p=>p.applyOptions({lineType:0,lineVisible:false,pointMarkersVisible:true,pointMarkersRadius:2}));
        await check(step+' SAR point raster '+pane,rows[37]);
        if(memory.line_command_count()===0)throw Error('stock renderer used for SAR markers');
        if(pane===1){
          const hits=[null,null];
          const callbacks=plots.map((p,i)=>event=>{hits[i]=[event.hoveredInfo?.type,event.hoveredInfo?.sourceKind,
            event.hoveredInfo?.paneIndex,event.hoveredSeries===p,event.hoveredInfo?.series===p]});
          charts.forEach((c,i)=>c.subscribeCrosshairMove(callbacks[i]));
          const hover=(i,x,y,type)=>{
            const canvas=charts[i].panes()[pane].getHTMLElement().querySelectorAll('canvas')[1],box=canvas.getBoundingClientRect();
            canvas.dispatchEvent(new MouseEvent(type,{bubbles:true,cancelable:true,view:window,clientX:box.left+x,clientY:box.top+y}));
          };
          const rivalStyle={color:'#3c81ac',lineWidth:1,lastValueVisible:false,priceLineVisible:false};
          const rivals=[charts[0].addSeries(LineSeries,rivalStyle,pane),addIndicatorPlot(charts[1],module,false,rivalStyle,pane)];
          rivals.forEach(r=>r.setData([32,38].map(k=>({time:values[k].time,value:values[35].value}))));
          try{
            for(const lineType of [0,1,2]){
              plots.forEach(p=>p.applyOptions({lineType,lineVisible:lineType!==0}));
              await check(step+' marker hit style '+lineType,rows[37]);
              for(const [dx,dy] of [[0,0],[2,2],[4,-1],[6,0],[0,9],[7,4],[-5,1],[-12,8],[18,-24]]){
                charts.forEach((c,i)=>{
                  const x=c.timeScale().timeToCoordinate(values[35].time)+dx,y=plots[i].priceToCoordinate(values[35].value)+dy;
                  hover(i,x,y,'mouseenter');hover(i,x,y,'mousemove');
                });
                if(JSON.stringify(hits[0])!==JSON.stringify(hits[1]))throw Error('line hit differs '+JSON.stringify({lineType,dx,dy,hits}));
                if(dx===0&&dy===0&&hits[1]?.[0]!=='series-point')throw Error('expected point event '+JSON.stringify(hits));
              }
            }
          }finally{charts.forEach((c,i)=>{hover(i,0,0,'mouseleave');c.unsubscribeCrosshairMove(callbacks[i]);c.clearCrosshairPosition();c.removeSeries(rivals[i])})}
        }
        charts.forEach((c,i)=>c.setCrosshairPosition(values[35].value,values[35].time,plots[i]));
        await check(step+' line crosshair '+pane,rows[37]);
        charts.forEach(c=>c.clearCrosshairPosition());
        plots.forEach(p=>p.setData([values[35]]));
        await check(step+' isolated point '+pane,rows[35]);
        plots.forEach(p=>p.setData([]));
        await check(step+' empty line '+pane,rows[37]);
        charts.forEach((c,i)=>c.removeSeries(plots[i]));
      }
      const markers=rows.slice(24,49).flatMap((bar,i)=>{
        const signal={time:bar.time,position:'aboveBar',shape:'arrowDown',color:'#af4a63',text:'MACD '+i};
        return i===10?[signal,{...signal,text:'Reversal'}]:[signal];
      });
      const plugins=[v1Signals(charts[0],series[0],markers),chartSignalMarkers(charts[1],module,series[1],markers)];
      await check(step+' crowded signal labels',rows[37]);
      for(const chart of charts){
        const x=chart.timeScale().timeToCoordinate(markers[10].time);
        mouse(chart,'mousemove',x,92);
      }
      await check(step+' stray motion after leaving chart',rows[37]);
      for(const chart of charts){
        const x=chart.timeScale().timeToCoordinate(markers[10].time);
        mouse(chart,'mouseenter',x,92);
        mouse(chart,'mousemove',x,92);
      }
      await check(step+' hovered simultaneous signals',rows[37]);
      for(const chart of charts){mouse(chart,'mouseleave',0,0);chart.clearCrosshairPosition()}
      plugins.forEach(plugin=>plugin.detach());
      await check(step+' detached labels',rows[37]);
      const allShapes=['arrowDown','arrowUp','square','circle'];
      const allPositions=['atPriceMiddle','atPriceTop','atPriceBottom','aboveBar','belowBar','inBar'];
      const markRows=allPositions.flatMap((position,i)=>allShapes.map((shape,j)=>{
        const row=rows[23+3*i+j];
        return {time:row.time+step/4,position,shape,id:'shape-'+i+'-'+j,price:row.close,
          text:(j%2?'测试42':'ES 98'),color:['#a93c71','#4a7b39'][i%2],size:[0,0.65,1,2.5][j]};
      })).sort((a,b)=>a.time-b.time);
      const primitives=[];
      const layers=series.map((s,i)=>{
        const attach=s.attachPrimitive.bind(s);
        s.attachPrimitive=p=>{primitives[i]=p;return attach(p)};
        try{return i?rustMarkers(charts[i],module,s,markRows):createSeriesMarkers(s,markRows)}
        finally{s.attachPrimitive=attach}
      });
      function hitTargets(){
        let hits=0;
        for(let x=1;x<charts[0].timeScale().width();x+=5.25){
          for(let y=2;y<charts[0].paneSize().height;y+=5.75){
            const [a,b]=primitives.map(p=>p.hitTest(x,y));
            if(a)hits++;
            if(JSON.stringify(a)!==JSON.stringify(b))throw Error('signal pointer '+JSON.stringify({x,y,a,b}));
          }
        }
        if(!hits)throw Error('signal hit test missed every marker');
      }
      await check(step+' every signal position shape size and gap',rows[37]);
      hitTargets();
      charts.forEach(c=>c.priceScale('right').applyOptions({invertScale:true}));
      await check(step+' inverted signals',rows[37]);hitTargets();
      const extraMarks=allShapes.map((shape,i)=>({time:rows[40+i].time,shape,position:'belowBar',color:'#9371af'}));
      const extraLayers=[createSeriesMarkers(series[0],extraMarks),rustMarkers(charts[1],module,series[1],extraMarks)];
      await check(step+' two independent marker layers',rows[37]);hitTargets();
      extraLayers.forEach(layer=>layer.detach());
      charts.forEach(c=>c.priceScale('right').applyOptions({invertScale:false}));
      layers.forEach(l=>l.setMarkers(markRows.filter((_,i)=>i%2)));
      series.forEach(s=>s.update({...rows[37],high:rows[37].high+1},true));
      await check(step+' changed markers and corrected series',rows[37]);hitTargets();
      layers.forEach(l=>l.setMarkers([]));
      await check(step+' empty marker layer',rows[37]);
      layers.forEach(l=>l.detach());
      series.forEach(s=>s.setData(rows));
      let clock=100,free=[null,null];
      const groups=[referenceLinks(()=>clock),createChartLinks(module,()=>clock)];
      // Replay a second tile's events onto each chart. Use different dates for
      // the source range and the target's candles as in a linked mixed layout.
      groups.forEach((g,i)=>{
        g.set(0,{});g.set(1,{chart:charts[i],candle:series[i],showFreeCrosshair:x=>{free[i]=x}});
        g.ready(0,true);g.ready(1,true);
      });
      const linkRange={from:rows[20].time-step/2,to:rows[58].time};
      clock=449;groups.forEach(g=>g.range(0,linkRange,true));
      await check(step+' linked initial quiet period',rows[37]);
      clock=450;groups.forEach(g=>g.range(0,linkRange,true));
      await check(step+' linked viewport',rows[37]);
      for(const [name,event] of [['on grid',{time:rows[37].time,point:{x:120,y:65}}],
                                  ['outside grid',{time:rows[37].time+step/2,point:{x:121,y:66}}],
                                  ['pointer left',{}]]){
        groups.forEach(g=>g.cross(0,event));
        if(free[0]!==free[1] || (name==='on grid'&&free[1]===null))throw Error('linked cursor differs '+name);
        await check(step+' linked crosshair '+name,rows[37]);
      }
      groups.forEach(g=>g.ready(1,false));
      groups.forEach(g=>g.cross(0,{time:rows[37].time,point:{x:120,y:65}}));
      if(free.some(x=>x!==null))throw Error('unready target showed crosshair');
      await check(step+' reloading linked target',rows[37]);
      const sourceHosts=charts.map(()=>document.body.appendChild(document.createElement('div')));
      const sources=sourceHosts.map(host=>createChart(host,view));
      try{
        const updates=[0,0],moves=[0,0];
        sources.forEach((source,i)=>{
          const candle=source.addSeries(CandlestickSeries);
          candle.setData(rows.filter((_,k)=>k%2===0));
          source.timeScale().setVisibleLogicalRange({from:12,to:27});
          groups[i].set(0,{chart:source,candle,showFreeCrosshair(){}});
          groups[i].ready(0,true);groups[i].ready(1,true);
        });
        await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
        clock+=400;
        sources.forEach((source,i)=>{
          const canvas=source.chartElement().querySelectorAll('canvas')[1],box=canvas.getBoundingClientRect();
          source.timeScale().subscribeVisibleTimeRangeChange(r=>{updates[i]++;groups[i].range(0,r,true)});
          source.subscribeCrosshairMove(event=>{moves[i]++;groups[i].cross(0,event)});
          canvas.dispatchEvent(new WheelEvent('wheel',{clientX:box.left+160,clientY:box.top+85,deltaY:-90,bubbles:true,cancelable:true}));
        });
        await check(step+' linked wheel from sparse source',rows[37]);
        if(updates.some(n=>n===0))throw Error('linked wheel did not change source dates');
        sources.forEach(s=>{mouse(s,'mouseenter',155,90);mouse(s,'mousemove',155,90)});
        await check(step+' linked mouse from sparse source',rows[37]);
        if(moves.some(n=>n===0)||free[1]===null||free[0]!==free[1])throw Error('linked mouse did not select the same candle '+JSON.stringify({moves,free}));
      }finally{sources.forEach(c=>c.remove());sourceHosts.forEach(e=>e.remove())}
      charts.forEach(c=>c.clearCrosshairPosition());
      charts.forEach(c=>c.timeScale().setVisibleLogicalRange({from:16,to:53}));
      await check(step+' linked viewport restore',rows[37]);
      const before=charts[0].timeScale().getVisibleLogicalRange();
      for(const chart of charts) {
        const canvas=chart.chartElement().querySelectorAll('canvas')[1], box=canvas.getBoundingClientRect();
        canvas.dispatchEvent(new WheelEvent('wheel',{clientX:box.left+150,clientY:box.top+100,deltaY:-90,bubbles:true,cancelable:true}));
      }
      await check(step+' wheel anchor',rows[37]);
      const zoomed=charts[0].timeScale().getVisibleLogicalRange();
      if(!wheelCount || zoomed.to-zoomed.from >= before.to-before.from)throw Error('wheel did not zoom');
      for(const chart of charts) {
        const canvas=chart.chartElement().querySelectorAll('canvas')[1], box=canvas.getBoundingClientRect();
        for(const [deltaX,deltaY,deltaMode] of [[4,-3,1],[9,17,0],[-1,1,2],[-38,0,0]]) {
          canvas.dispatchEvent(new WheelEvent('wheel',{clientX:box.left+170,clientY:box.top+100,deltaX,deltaY,deltaMode,bubbles:true,cancelable:true}));
        }
      }
      await check(step+' trackpad burst',rows[37]);
      const preDrag=charts[0].timeScale().getVisibleLogicalRange();
      for(const chart of charts) {
        mouse(chart,'mousedown',150);mouse(chart,'mousemove',165);mouse(chart,'mousemove',190);mouse(chart,'mousemove',210);mouse(chart,'mouseup',210);
      }
      charts.forEach(c=>c.clearCrosshairPosition());
      await check(step+' mouse drag',rows[37]);
      if(!panCount || Math.abs(charts[0].timeScale().getVisibleLogicalRange().to-preDrag.to)<1)throw Error('drag did not pan');
      const previousGrid=structuredClone(charts[0].options().grid);
      const previousCursor=structuredClone(charts[0].options().crosshair);
      for(const style of [0,1,2,3,4]){
        const reverseStyle=4-style;
        for(const chart of charts){
          chart.applyOptions({grid:{
            vertLines:{style,color:'#985bb2',visible:style!==3},horzLines:{style:reverseStyle,color:'#99bcdd',visible:style!==2}
          },crosshair:{mode:style%3,vertLine:{style,width:1+style%3,color:'#cc6677',visible:style!==2},
                      horzLine:{style:reverseStyle,width:1+reverseStyle%3,color:'#009988',visible:style!==3}}});
          mouse(chart,'mousemove',160,70);
        }
        await check(step+' pane grid and pointer style '+style,rows[37]);
        charts.forEach((c,i)=>c.setCrosshairPosition(rows[37].close,rows[37].time,series[i]));
        await check(step+' pane grid and linked cursor style '+style,rows[37]);
      }
      charts.forEach(c=>{c.clearCrosshairPosition();c.applyOptions({grid:previousGrid,crosshair:previousCursor})});
      const countBeforeScale=panCount;
      for(const chart of charts) {
        const pane=chart.panes()[0].getHTMLElement(),box=pane.getBoundingClientRect();
        const canvas=[...pane.querySelectorAll('canvas')].filter(c=>c.getBoundingClientRect().left>=box.left+chart.paneSize().width-1).at(-1);
        if(!canvas)throw Error('missing price axis canvas');
        const axis=canvas.getBoundingClientRect();
        for(const [type,y] of [['mousedown',109],['mousemove',118],['mousemove',165],['mouseup',165]]) {
          canvas.dispatchEvent(new MouseEvent(type,{bubbles:true,cancelable:true,button:0,buttons:type==='mouseup'?0:1,view:window,clientX:axis.left+9,clientY:axis.top+y}));
        }
        chart.clearCrosshairPosition();
      }
      await check(step+' right axis drag',rows[37]);
      if(panCount===countBeforeScale || charts.some(c=>c.priceScale('right').options().autoScale))throw Error('axis did not scale');
      charts.forEach(c=>c.priceScale('right').setAutoScale(true));
      const panned=panCount;
      for(const chart of charts) {
        mouse(chart,'mousedown',150);mouse(chart,'mousemove',152,101);mouse(chart,'mouseup',152,101);
        chart.clearCrosshairPosition();
      }
      await check(step+' click jitter',rows[37]);
      if(panCount!==panned)throw Error('short click moved viewport');
      for(const chart of charts) {
        chart.applyOptions({handleScroll:{pressedMouseMove:false}});
        mouse(chart,'mousedown',150);mouse(chart,'mousemove',165);mouse(chart,'mousemove',190);mouse(chart,'mousemove',210);mouse(chart,'mouseup',210);
        chart.clearCrosshairPosition();
      }
      await check(step+' disabled drag',rows[37]);
      if(panCount!==panned || charts[1].options().handleScroll.pressedMouseMove)throw Error('disabled drag captured');
      charts.forEach(c=>c.applyOptions({handleScroll:{pressedMouseMove:true}}));
      for(const inverted of [true,false]){
        charts.forEach(c=>c.priceScale('right').applyOptions({invertScale:inverted,scaleMargins:{top:.15,bottom:.07}}));
        await check(step+' inverted='+inverted,rows[37]);
      }
      for(const mode of [1,2,3,0]){
        charts.forEach(c=>c.priceScale('right').applyOptions({mode,autoScale:true}));
        await check(step+' scale mode '+mode,rows[37]);
      }
      charts.forEach(c=>c.priceScale('right').setVisibleRange({from:88,to:108}));
      await check(step+' manual linear scale',rows[37]);
      for(const chart of charts) {
        mouse(chart,'mousedown',155);mouse(chart,'mousemove',170,106);mouse(chart,'mousemove',194,114);mouse(chart,'mousemove',216,142);mouse(chart,'mouseup',216,142);
        chart.clearCrosshairPosition();
      }
      await check(step+' manual two-axis pan',rows[37]);
      if(panCount===panned)throw Error('manual price-axis pan did not reach Rust');
      charts.forEach(c=>c.priceScale('right').applyOptions({autoScale:true,scaleMargins:{top:.2,bottom:.1}}));
      charts.forEach((c,i)=>c.setCrosshairPosition(rows[37].close,rows[37].time,series[i]));
      await check(step+' crosshair',rows[37]);
      charts.forEach(c=>c.clearCrosshairPosition());
      charts.forEach(c=>c.timeScale().setVisibleLogicalRange({from:-40,to:120}));
      await check(step+' narrow bars',rows[37]);
      const overlayOptions={lastValueVisible:false,priceLineVisible:false,autoscaleInfoProvider:()=>null};
      const overlays=[charts[0].addSeries(CandlestickSeries,overlayOptions),addMainCandles(charts[1],module,overlayOptions)];
      const signals=rows.map((r,i)=>i%8===0?{...r,color:'#af53ac',borderColor:'#cc4488',wickColor:'#336699'}:{time:r.time});
      overlays.forEach(s=>s.setData(signals));
      await check(step+' sparse indicator overlay',rows[37]);
      charts.forEach((c,i)=>c.removeSeries(overlays[i]));
      const next={...rows.at(-1),time:blank.time};
      series.forEach(s=>s.update(next));
      charts.forEach(c=>c.timeScale().scrollToPosition(0,false));
      await check(step+' append',next);
      series.forEach(s=>s.update({...next,close:next.open+0.125}));
      await check(step+' correction',next);
      for(const enabled of [true,false]){
        charts.forEach(c=>c.applyOptions({handleScale:{pinch:enabled}}));
        const count=pinchCount,initial=charts[0].timeScale().getVisibleLogicalRange();
        const a=[0,125,98],b=[1,225,108],c=[1,267,125],d=[1,315,133],e=[1,288,101];
        for(const chart of charts){
          touch(chart,'touchstart',[a],[a]);touch(chart,'touchstart',[a,b],[b]);
          touch(chart,'touchmove',[a,c],[c]);touch(chart,'touchmove',[a,d],[d]);
        }
        await check(step+' pinch burst enabled='+enabled,next);
        for(const chart of charts){
          touch(chart,'touchmove',[a,e],[e]);touch(chart,'touchend',[a],[e]);touch(chart,'touchend',[],[a]);
          chart.clearCrosshairPosition();
        }
        await check(step+' pinch release enabled='+enabled,next);
        const after=charts[0].timeScale().getVisibleLogicalRange();
        if(enabled && (pinchCount!==count+3 || after.to-after.from>=initial.to-initial.from))throw Error('missing Rust pinch zoom');
        if(!enabled && (pinchCount!==count || Math.abs(initial.to-after.to)>1e-8))throw Error('disabled pinch zoomed');
      }
      series.forEach((s,i)=>{s.detachPrimitive(rays[i]);s.detachPrimitive(labels[i]);s.detachPrimitive(underlays[i])});
      charts.forEach(c=>c.applyOptions({handleScale:{pinch:true}}));
      const countBeforeInterrupt=pinchCount;
      for(const chart of charts){
        const a=[0,125,98],b=[1,225,108],c=[1,240,115],third=[2,330,130];
        touch(chart,'touchstart',[a],[a]);touch(chart,'touchstart',[a,b],[b]);
        touch(chart,'touchstart',[a,b,third],[third]);
        touch(chart,'touchmove',[a,c,third],[c]);
        touch(chart,'touchend',[a,c],[third]);
        touch(chart,'touchend',[a],[c]);touch(chart,'touchend',[],[a]);
        chart.clearCrosshairPosition();
      }
      await check(step+' third finger interrupts pinch',next);
      if(pinchCount!==countBeforeInterrupt)throw Error('three-finger movement zoomed');
      // A real desktop gesture follows the browser's synthetic mouse suppression window.
      await new Promise(resolve=>setTimeout(resolve,550));
    }
    const kernel=new WebAssembly.Instance(module,{canvas:{rect(){},label(){}}}).exports;
    for(const [sample,base,amplitude] of [['small positive',2e-7,1e-8],['negative',-15,1],['cross zero',0,1e-5]]){
      const rows=Array.from({length:64},(_,i)=>{
        const open=base+amplitude*Math.cos(i/7),close=open+amplitude*.2*(i%3-1);
        return {time:1704067200+i*300,open,close,high:Math.max(open,close)+amplitude*.18,
                low:Math.min(open,close)-amplitude*.24,color:close>=open?'#45caa6':'#ed6b7d'};
      });
      times=rows.map(r=>r.time);
      charts.forEach(c=>c.priceScale('right').applyOptions({mode:0,autoScale:true}));
      for(const s of series){
        s.applyOptions({priceFormat:{type:'price',minMove:1e-10,precision:10}});
        s.setData(rows);
      }
      for(const mode of [1,2,3]){
        charts.forEach(c=>c.priceScale('right').applyOptions({mode,autoScale:true}));
        for(const [from,to] of [[0,60],[15,45]]){
          charts.forEach(c=>c.timeScale().setVisibleLogicalRange({from,to}));
          await check(sample+' mode '+mode+' from '+from,rows[30]);
          const visible=rows.slice(from,to+1);
          const project=p=>series[0].priceToCoordinate(p);
          if(!configureCandleAxis(kernel,series[1],mode))throw Error(sample+' unexpectedly delegated to host');
          for(const row of visible)for(const p of [row.open,row.high,row.low,row.close]){
            const difference=Math.abs(project(p)-kernel.price_y(p));
            if(!(difference<1e-7))throw Error(sample+' coordinate error '+difference+' at '+p);
          }
        }
      }
    }
    for(const step of [1,1800,86400]){
      const candles=Array.from({length:96},(_,i)=>({
        time:Date.UTC(2023,11,31,23,59,45)/1000+(i-16)*step,
        open:104,close:106+(i%5)*.25,high:109,low:102,color:'#45caa6'
      }));
      charts.forEach(c=>c.priceScale('right').applyOptions({mode:0,autoScale:true}));
      for(const s of series)s.applyOptions({priceFormat:{type:'price',precision:2,minMove:.01},borderVisible:false});
      for(const [first,last] of [[16,88],[0,96],[0,55]]){
        const slice=candles.slice(first,last),probe=slice[24];
        times=slice.map(r=>r.time);
        series.forEach(s=>s.setData(slice.map((row,i)=>i%5===1?{time:row.time}:row)));
        for(const [uniformDistribution,ignoreWhitespaceIndices] of [[false,false],[false,true],[true,true],[true,false]]){
          charts.forEach(c=>{
            c.timeScale().applyOptions({uniformDistribution,ignoreWhitespaceIndices,timeVisible:step<86400,secondsVisible:step===1});
            c.timeScale().fitContent();
          });
          await check('ticks '+[step,first,last,uniformDistribution,ignoreWhitespaceIndices],probe);
        }
      }
    }
    const priceRows=Array.from({length:44},(_,i)=>({
      time:1704205800+i*60,open:12+i/32,close:12+(i+2)/32,high:12+(i+4)/32,low:12+(i-4)/32,color:'#45caa6'
    }));
    times=priceRows.map(bar=>bar.time);
    const labels=[[],[]];
    charts.forEach((c,i)=>{
      c.applyOptions({localization:{tickmarksPriceFormatter:values=>{
        labels[i]=values.slice();
        return values.map(price=>price.toFixed(4));
      }}});
      series[i].setData(priceRows);
      c.timeScale().fitContent();
    });
    for(const minMove of [.01,1/32,.2,1e-10]){
      series.forEach(s=>s.applyOptions({priceFormat:{type:'price',minMove,precision:8}}));
      for(const [density,edges,invert,mode] of [[2.5,false,false,0],[1,true,false,0],[3,true,true,0],[1.75,true,false,1]]){
        labels.forEach(arr=>{arr.length=0});
        charts.forEach(c=>c.priceScale('right').applyOptions({mode,autoScale:true,scaleMargins:{top:0,bottom:0},
          ensureEdgeTickMarksVisible:edges,entireTextOnly:edges,invertScale:invert,tickMarkDensity:density}));
        const name='price ticks '+[minMove,density,edges,invert,mode];
        await check(name,priceRows[22]);
        if(!labels[0].length||JSON.stringify(labels[0])!==JSON.stringify(labels[1]))
          throw Error(name+' formatter values differ '+JSON.stringify(labels));
      }
    }
    const negative=priceRows.map(bar=>({...bar,open:bar.open-25,close:bar.close-25,low:bar.low-25,high:bar.high-25}));
    series.forEach(s=>s.setData(negative));
    for(const mode of [0,1]){
      charts.forEach(c=>c.priceScale('right').applyOptions({mode,ensureEdgeTickMarksVisible:true,tickMarkDensity:1.6}));
      await check('negative edge prices '+mode,negative[22]);
      if(JSON.stringify(labels[0])!==JSON.stringify(labels[1]))throw Error('negative edge formatter mismatch');
    }
    for(const fontSize of [9,18]){
      for(const [fixLeftEdge,fixRightEdge,allowBoldLabels,ticksVisible] of [
        [true,false,true,true],[false,true,false,true],[true,true,false,false],[true,true,true,true]
      ]){
        charts.forEach(c=>{
          c.applyOptions({layout:{fontSize},timeScale:{fixLeftEdge,fixRightEdge,allowBoldLabels,ticksVisible,
            borderVisible:true,tickMarkFormatter:stamp=>'交易时段 · '+new Date(stamp*1000).toISOString().slice(11,19)}});
          c.timeScale().fitContent();
        });
        await check('time labels '+[fontSize,fixLeftEdge,fixRightEdge,allowBoldLabels,ticksVisible],negative[22]);
      }
    }
    // Several nearly equal last-price labels share each edge and the center
    // source. Exercise the default order, inversion and enabling alignment again.
    for(const c of charts){
      c.priceScale('right').applyOptions({mode:0,autoScale:false});
      c.priceScale('right').setVisibleRange({from:-13.25,to:-11.25});
    }
    const lines=series.map(s=>[-13.23,-13.21,-13.19,-12.1,-12.09,-12.08,-11.32,-11.3,-11.28].map(
      (price,i)=>s.createPriceLine({price,title:'价 '+i,color:'#60508c',lineVisible:false,axisLabelVisible:true})));
    for(const alignLabels of [false,true])for(const invertScale of [false,true]){
      charts.forEach(c=>c.priceScale('right').applyOptions({alignLabels,invertScale}));
      await check('price line labels '+[alignLabels,invertScale],negative[22]);
    }
    series.forEach((s,i)=>lines[i].forEach(line=>s.removePriceLine(line)));
    const leftSeries=charts.map((c,i)=>i?addIndicatorPlot(c,module,false,{priceScaleId:'left',priceFormat:{type:'price',precision:4,minMove:.0001}},0):
      c.addSeries(LineSeries,{priceScaleId:'left',priceFormat:{type:'price',precision:4,minMove:.0001}}));
    leftSeries.forEach(s=>s.setData(negative.map(row=>({time:row.time,value:row.close/100}))));
    for(const [border,ticks,font] of [[true,true,10],[true,false,14],[false,true,18],[false,false,12]]) {
      for(const c of charts)c.applyOptions({leftPriceScale:{visible:true,ticksVisible:ticks,borderVisible:border,borderColor:'#f5b142',textColor:'#8962ac'},
        rightPriceScale:{ticksVisible:border,borderVisible:ticks,borderColor:'#1bca9d',textColor:'#008577'},
        layout:{fontSize:font},localization:{priceFormatter:value=>'价 '+value.toFixed(4)}});
      await check('paint left and right price axes '+[border,ticks,font],negative[22]);
    }
    // Both cursor labels and user-provided axis views pass through the same time label painter.
    for(const [anchor,text,tick] of [[-8,'左端 12:34:56',true],[.33,'12月十一日',false],[.98,'99999 · CLOSE',true],[1.1,'',true]]){
      const primitives=charts.map((chart,i)=>{
        const at=anchor<0?anchor:chart.timeScale().width()*anchor;
        const primitive={timeAxisViews:()=>[{coordinate:()=>at,text:()=>text,visible:()=>true,
          tickVisible:()=>tick,textColor:()=>'#fff4b0',backColor:()=>'#702a55'}]};
        series[i].attachPrimitive(primitive);
        chart.applyOptions({crosshair:{vertLine:{labelVisible:true,labelBackgroundColor:'#67449e'}},
          localization:{timeFormatter:()=>'确认 · 09:30:21'},timeScale:{ticksVisible:tick}});
        chart.setCrosshairPosition(negative[22].close,negative[22].time,series[i]);
        return primitive;
      });
      await check('time pointer and primitive labels '+[anchor,text,tick],negative[22]);
      series.forEach((s,i)=>s.detachPrimitive(primitives[i]));
    }
    for(const [coord,fixed,tick,label] of [[-3,0,true,'开盘 10.50'],[19.5,undefined,false,'买入A'],[80,34,true,''],[225.5,192.25,true,'高低 · 102.34']]){
      const extra=leftSeries.map((s,i)=>{
        const view={coordinate:()=>coord,fixedCoordinate:()=>fixed,text:()=>label,textColor:()=>'#ffda65',
          backColor:()=>'#334567',tickVisible:()=>tick};
        const primitive={priceAxisViews:()=>[view]};s.attachPrimitive(primitive);
        charts[i].priceScale('left').applyOptions({ticksVisible:tick,alignLabels:true});
        charts[i].applyOptions({crosshair:{horzLine:{labelBackgroundColor:'#612f75',labelVisible:true}}});
        return primitive;
      });
      await check('left price badge '+[coord,fixed,tick,label],negative[22]);
      leftSeries.forEach((s,i)=>s.detachPrimitive(extra[i]));
    }
    return comparisons;
  } finally {unbindPinch();unbindDrag();unbind();charts.forEach(c=>c.remove())}
}
