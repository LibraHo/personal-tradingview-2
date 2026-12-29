import {macd} from './indicatorMath';
import {macdLayers} from './mainMarks';
import {workspaceView} from './workspaceModel';
import {browserInstance} from './browserModel';
import {plotRows} from './histogramColors';
import {macdDisplay} from './indicatorMath';
import {dullEvidence,macdStructure,macdDivergences,macdNearCross} from './macdStructure';
import {macdPaneSignals} from './mainMarks';
import {calculate,DAILY,defaults,timing,type Options} from './enhancedMacd';
import {chartMacd,editableParameters} from './indicatorParameterModel';
import type {Bar,Indicator} from './indicators';
import type {SeriesMarkerBar,Time} from 'lightweight-charts';

export const secondPeriods=[5,15,30,60,120,240,DAILY];
export const periodName=(minutes:number)=>minutes===DAILY?'日线':minutes===60?'1 小时':minutes+' 分钟';
export function upperColors(ind:Indicator,p:Settings){
  const colors={...ind.colors};
  for(const [key,value] of Object.entries(p.secondColors??{})){
    if(typeof value==='string'&&/^#[0-9a-f]{6}$/i.test(value))colors[key]=value;
  }
  return colors;
}
type Settings=Record<string,unknown>;
type Extra={independent:boolean;owner:Indicator;params:Settings;options:Options;closed:boolean};
type Entry={ind:Indicator;extra?:Extra};

export function secondPeriod(period:string,selected:unknown){
  if(!/^\d+m$/.test(period))return null;
  const small=parseInt(period);
  if(!small)return null;
  const large=secondPeriods.find(n=>n===Number(selected||30));
  const core=browserInstance() as unknown as {v2_macd_upper:(a:number,b:number)=>boolean};
  return large&&core.v2_macd_upper(small,large)?{small,large}:null;
}

// A render-only sibling. Never add it to the workspace, main marks, scans or subscriptions.
export function macdPanes(indicators:Indicator[],period:string):Entry[]{
  const entries:Entry[]=[];
  for(const ind of indicators){
    if(ind.name==='MACD'&&ind.pane!=='main'){
      const p=editableParameters(ind.params);
      const pair=p.secondEnabled===true&&secondPeriod(period,p.secondPeriod);
      if(pair){
        const [fast,slow,signal]=chartMacd(p);
        const independent=pair.large!==DAILY&&(pair.large%pair.small!==0||p.secondSync!==false);
        const options={...defaults,...pair,small:pair.large%pair.small!==0?pair.large:pair.small,fast,slow,signal,bFast:fast,bSlow:slow,bSignal:signal};
        for(const key of ['bFast','bSlow','bSignal','near','pivot','window','zero','cross','strength','er','adx','votes'] as const){
          const value=p['second_'+key];
          if(typeof value==='number'&&value>=0&&value<=500){
            const ratio=['near','strength','er'].includes(key);
            options[key]=ratio?value:Math.max(1,Math.trunc(value));
          }
        }
        if(options.bFast>=options.bSlow||options.bSignal<2){
          Object.assign(options,{bFast:fast,bSlow:slow,bSignal:signal});
        }
        const closed=p.secondMode==='close';
        entries.push({ind:{...ind,id:ind.id+'::second',pane:'separate',
          colors:upperColors(ind,p),title:'MACD · '+periodName(pair.large)+' · '+(independent&&p.secondSync!==false?'同周期确认':closed?'收线':'试算')},extra:{independent,owner:ind,options,params:p,closed}});
      }
    }
    entries.push({ind});
  }
  return entries;
}

export function secondLineStyle(p:Settings){
  return {lineStyle:p.secondLineStyle==='dashed'?2:0,lineWidth:2,priceLineVisible:false,lastValueVisible:false} as const;
}
export const stripRatio=1;
type Pane={getStretchFactor:()=>number;setStretchFactor:(factor:number)=>void};
type Position={id:string;target:number;strip:boolean;compact?:boolean;macd?:boolean;credited?:number};

// Move sizes with the indicators when a strip is inserted or removed.
// A normal data refresh must not undo a user's resize.
export function sizeStrips(panes:Pane[],previous:Position[],current:Position[],available=0){
  if(!previous.length&&!current.some(item=>item.strip||item.compact||item.macd))return;
  for(const p of current)if(p.compact)p.credited=previous.find(old=>old.id===p.id&&old.compact)?.credited;
  if(previous.length===current.length&&previous.every((p,i)=>p.id===current[i].id&&p.target===current[i].target&&p.compact===current[i].compact))return;
  const saved=new Map(previous.map(p=>[p.id,panes[p.target]?.getStretchFactor()]));
  const fresh=current.filter(p=>p.compact&&!previous.some(old=>old.id===p.id&&old.compact));
  const removed=previous.reduce((sum,p)=>sum+(p.credited&&!current.some(c=>c.compact&&c.id===p.id)?p.credited:0),0);
  const main=panes[0]?.getStretchFactor()??1;
  const base=removed<main?main-removed:main;
  if(base!==main)panes[0].setStretchFactor(base);
  for(const {id,target,strip} of current){
    const pane=panes[target];
    if(!pane)continue;
    const weight=saved.get(id)??(strip?stripRatio*(saved.get(id.slice(0,-8))??1):1);
    if(weight!==pane.getStretchFactor())pane.setStretchFactor(weight);
  }
  // Only size newly mounted six-pulse panes. Leave manual resizing intact on refresh.
  if(available<=0||!fresh.length&&previous.length)return;
  const total=base+current.reduce((sum,p)=>sum+(panes[p.target]?.getStretchFactor()??0),0);
  let returned=0;
  for(const p of fresh){
    const pane=panes[p.target];if(!pane)continue;
    const old=pane.getStretchFactor(),next=Math.min(old,98*total/available);
    p.credited=old-next;
    returned+=p.credited;
    if(next!==old)pane.setStretchFactor(next);
  }
  // Only on the first layout. Subsequent ticks, mode changes and drag resizes keep the user's pane sizes.
  if(!previous.length){
    for(const p of current){
      const pane=panes[p.target];if(!p.macd||!pane)continue;
      const old=pane.getStretchFactor();
      const add=Math.max(0,Math.min(192*total/available-old,base+returned-total*.39));
      if(add>0){pane.setStretchFactor(old+add);returned-=add}
    }
  }
  if(returned!==0)panes[0].setStretchFactor(base+returned);
}

// Measure actual displayed samples, never repeated cursor values between closes.
export function adhesionRuns(gaps:number[],ratio:number){
  return workspaceView<number[]>('market_v2',{op:'adhesion',values:gaps,ratio});
}

type Signal={index:number;text:string;marker:Omit<SeriesMarkerBar<Time>,'time'>};
export function secondLayer(bars:Bar[],extra:Extra,us:boolean,light:boolean,now:number,daily:Bar[]=[]){
  const {options:o,params:p,closed}=extra;
  const first=bars[0];
  const calendar=new Intl.DateTimeFormat('sv-SE',{timeZone:us?'America/New_York':'Asia/Shanghai'});
  const day=(bar:Bar)=>bar.trade_date||calendar.format(bar.time*1000);
  const history=o.large===DAILY&&first?daily.filter(b=>b.time<first.time&&day(b)<day(first)&&
    (!b.adjustment||!first.adjustment||b.adjustment===first.adjustment)).slice(-400):[];
  const {rows,events,confirmed}=calculate(bars,o,us,now,history);
  // Keep the last confirmed values for cursor readouts. Plot only actual samples.
  let last=history.length?confirmed[history.length-1].p:null;
  const points=rows.map(r=>{
    if(r.done)last=closed?r.confirmed:r.live;
    return last;
  });
  const plotted={macd:points.map(v=>v?.dif??null),signal:points.map(v=>v?.dea??null),
    ...(p.secondHistogram===false?{}:{hist:macdDisplay(points.map(v=>v?.h??null))})};
  const opacity=typeof p.secondOpacity==='number'?Math.max(.1,Math.min(1,p.secondOpacity/100)):.8;
  const indices:number[]=[],spans:number[]=[];
  let start=0;
  rows.forEach((r,i)=>{
    if(r.finish!==rows[i-1]?.finish||!rows[i-1]?.done)start=i;
    if(closed?r.settled:r.done){
      indices.push(i);
      spans.push(closed?i-start+1:1);
    }
  });
  const samples=indices.map(i=>bars[i]);
  function data(plot:Parameters<typeof plotRows>[0],values:(number|null)[]){
    const result=plotRows(plot,samples,indices.map(i=>values[i]));
    return closed&&plot.histogram?result.map((row,i)=>({...row,span:spans[i]})):result;
  }
  const signals:Signal[]=[];
  const evidence=new Map<number,string>();
  const sticky=new Map<number,number>();
  const adhesion=p.secondAdhesion??p.secondCross;
  if(adhesion){
    const ratio=typeof p.second_gapPercent==='number'?Math.max(1,Math.min(50,p.second_gapPercent))/100:.2;
    const runs=adhesionRuns(indices.map(i=>Math.abs(points[i]!.h)),ratio);
    runs.forEach((n,j)=>{if(n>=2)sticky.set(indices[j],n)});
  }
  if(p.secondStructure||p.secondRegularDivergences||p.secondNearCross){
    const candles=confirmed.map(r=>r.bar),dif=confirmed.map(r=>r.p.dif),hist=confirmed.map(r=>r.p.h);
    const structures=p.secondStructure?macdStructure(candles,dif,hist,p.strictStructure!==false):[];
    for(const [j,note] of dullEvidence(candles,dif,hist,structures)){
      if(confirmed[j].i>=0)evidence.set(confirmed[j].i,note);
    }
    const hints=[
      ...structures,
      ...(p.secondRegularDivergences?macdDivergences(candles,dif):[]),
      ...(p.secondNearCross?macdNearCross(hist):[]),
    ];
    for(const signal of macdPaneSignals(hints,light,p.secondLabels!==false)){
      const index=confirmed[signal.index].i;
      if(index<0)continue;
      if(p.secondFilter===true&&rows[index].chop&&!signal.text.includes('消失'))continue;
      signals.push({...signal,index});
    }
  }
  for(const e of events){
    if(!e.big||e.label.startsWith('局部'))continue;
    if(e.label.includes('钝化'))continue;
    const divergence=e.label.includes('背离');
    if(divergence?p.secondDivergences!==true:p.secondCross!==true)continue;
    if(closed&&(!rows[e.i].settled||/试算|接近|折返|撤销/.test(e.label)))continue;
    if(p.secondFilter===true&&rows[e.i].chop&&!/失效|撤销|消失/.test(e.label))continue;
    const above=divergence?e.side>0:e.side<0;
    const weak=sticky.has(e.i)&&/^(确认|试算)[金死]叉$/.test(e.label);
    const label=weak?e.label.replace('确认','粘合').replace('试算','试算粘合'):e.label;
    signals.push({index:e.i,text:label,marker:{position:above?'aboveBar':'belowBar',shape:'circle',size:.55,
      color:above?(light?'#963740':'#ff999e'):(light?'#146754':'#60d7bb'),
      text:p.secondLabels===false?undefined:label}});
  }
  const occupied=new Set(signals.map(s=>s.index));
  for(const [index,n] of sticky){
    if(n!==2||occupied.has(index))continue;
    signals.push({index,text:'双线粘合',marker:{position:'belowBar',shape:'circle',size:.4,
      color:light?'#52699b':'#acbce3',text:p.secondLabels===false?undefined:'粘合'}});
  }
  signals.sort((a,b)=>a.index-b.index);
  const detail=(i:number)=>{
    const row=rows[i]?.done?rows[i]:rows[i-1];
    if(!row)return '';
    const notes:string[]=[];
    if(evidence.has(i))notes.push(evidence.get(i)!);
    if(sticky.has(i))notes.push('双线粘合 '+sticky.get(i)+' 根');
    if(row.count<o.bSlow)notes.push('预热中');
    if(p.secondFilter===true&&row.chop)notes.push('震荡');
    else if(p.secondJoint===true)notes.push(row.joint);
    if(p.secondCritical===true&&row.nextCritical!==null){
      const diff=row.nextCritical-row.bar.close;
      notes.push((row.settled?'下根':'')+'临界价 '+Number(row.nextCritical.toPrecision(6))+
        ' ('+(diff>=0?'+':'')+diff.toFixed(2)+' / '+(100*diff/row.bar.close).toFixed(2)+'%)');
    }
    if(!closed&&p.secondMotion===true)notes.push('H '+row.live.h.toFixed(3)+'  V '+row.velocity.toFixed(3)+'  A '+row.acceleration.toFixed(3));
    return notes.join(' · ');
  };
  return {plotted,signals,detail,data,opacity,structure:false};
}


// Keep the shared time scale on the chart candles. A slot can hold several
// independent MACD samples, each calculated before aligning it to that slot.
export function independentLayer(chart:Bar[],source:Bar[],extra:Extra,us:boolean,light:boolean,now:number,minutes:number){
  const options={...extra.options,small:extra.options.large};
  const ends=chart.map(bar=>bar.bar_label==='end'?bar.time:
    timing(bar,{...options,small:minutes,large:minutes},us).end);
  const slots:number[][]=chart.map(()=>[]);
  const targets=new Map<number,number>();
  let slot=0;
  for(const [i,bar] of source.entries()){
    const end=bar.bar_label==='end'?bar.time:timing(bar,options,us).end;
    while(slot<ends.length&&ends[slot]<end)slot++;
    if(slot===ends.length)break;
    if(end<=ends[slot]-minutes*60||end>now)continue;
    slots[slot].push(i);
    targets.set(i,slot);
  }
  const layer=(()=>{
    if(extra.params.secondSync===false)return secondLayer(source,{...extra,options},us,light,now);
    // Run the ordinary pane with the same indicator settings before mapping to chart slots.
    const closed=source.filter(bar=>(bar.bar_label==='end'?bar.time:timing(bar,options,us).end)<=now);
    const values=macd(closed.map(b=>b.close),...chartMacd(extra.params));
    const direct=macdLayers(extra.owner,closed,values,extra.params,light);
    const plotted:Record<string,(number|null)[]>={...direct.plotted};
    if(extra.params.secondHistogram===false)delete plotted.hist;
    const opacity=typeof extra.params.secondOpacity==='number'?Math.max(.1,Math.min(1,extra.params.secondOpacity/100)):.8;
    return {signals:direct.signals??[],plotted,opacity,structure:false,detail:(_index:number)=>''};
  })();
  const plotted:Record<string,(number|null)[]>={};
  const originals=new Map<(number|null)[],(number|null)[]>();
  for(const [name,values] of Object.entries(layer.plotted)){
    let last:number|null=null;
    const aligned=slots.map(group=>group.length?(last=values[group.at(-1)!]??null):last);
    plotted[name]=aligned;
    originals.set(aligned,values);
  }
  function data(plot:Parameters<typeof plotRows>[0],aligned:(number|null)[]){
    const values=originals.get(aligned)!;
    const samples=plotRows(plot,source,values);
    const byTime=new Map(samples.map(row=>[Number(row.time),row]));
    return slots.flatMap((group,index)=>{
      const points=group.flatMap(i=>{
        const row=byTime.get(source[i].time);
        return row?.value==null?[]:[{value:row.value,color:row.color}];
      });
      return points.length?[{time:chart[index].time,value:points.at(-1)!.value,points}]:[];
    });
  }
  const signals=layer.signals.flatMap(signal=>{
    const index=targets.get(signal.index);
    return index===undefined?[]:[{...signal,index}];
  });
  const detail=(index:number)=>{
    const i=slots[index]?.at(-1);
    return i===undefined?'':layer.detail(i);
  };
  return {...layer,plotted,signals,detail,data};
}
