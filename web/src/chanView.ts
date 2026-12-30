// Display state only. The server owns every structural decision and timestamp.
export type ChanMode='reference'|'confirmed'|'recursive';
export type ChanOptions=Record<string,unknown>;
export const modeLabels={reference:'参考',confirmed:'确认',recursive:'递归'};
export function chanMode(options:ChanOptions):ChanMode {
 const m=options.structureMode;
 return m==='confirmed'||m==='recursive'?m:'reference';
}
export function showDivergence(opts:ChanOptions,trend:boolean){
 const enabled=trend?opts.trendDiv:opts.rangeDiv;
 return typeof enabled==='boolean'?enabled:chanMode(opts)==='reference'||opts.lockedDiv!==false;
}
export function chanRequest(options:ChanOptions){
 const reference=chanMode(options)==='reference';
 return {six:reference&&options.six===true,policy:reference?sensitivity(options):'strict'};
}
export type LockedLeg={raw_gap?:number;force?:{area:number;peak:number;dif:number;warm:boolean;votes?:number;
 prior?:{from:number;to:number;price:number;area:number;peak:number;dif:number};
 zone?:{known:number;low:number;high:number;gap:number;held_at_lock?:boolean;reclaim?:number|null}};from:number;to:number;p0:number;p1:number;known_bar:number;outside_bar?:number|null;first_seen_at?:number};
export type LockedCenter={
 low:number;high:number;entry_start?:number|null;origin_time:number;formed_bar:number;known_bar:number;
 relation:"first"|"higher"|"lower"|"expansion"|"overlapping";dd:number;gg:number;nine_leg_watch:boolean;
 last_leg:number;last_bar:number;exit?:{side:string;known_bar:number;retest_bar:number}|null;
};
export type ChanPreview={
 kind:string;time:number;price:number;as_of:number;fractal_at:number|null;
 sensitivity:'balanced'|'early';boundary:number;reason:string;
 metrics:null|{area_ratio:number;peak_ratio:number;dif:number;base_dif:number;votes:number;from:number;to:number;start:number;trend:boolean};
};
export function sensitivity(opts:ChanOptions){
 return opts.chanPolicy==='early'||opts.chanPolicy==='strict'?opts.chanPolicy:'balanced';
}
export type SwingCandidate=Pick<ChanPreview,'time'|'price'|'kind'|'boundary'|'sensitivity'|'metrics'>&{
 observed_at:number;parent_time:number;invalid_at:number|null;
};
export type PenDivergence=Omit<NonNullable<ChanPreview['metrics']>,'trend'>&{
 side:'top'|'bottom';time:number;price:number;prior_price:number;known_bar:number|null;pending:boolean;
};
export type ChanCandle={time:number;high:number;low:number};
export type ChanAnalysis={
 tail?:{time:number;price:number;top:boolean;state:'pending'}|null;
 pen_divergences?:PenDivergence[];
 swing_candidates?:SwingCandidate[];
 previews?:ChanPreview[];
 engine_version:string;multi_timeframe?:ComparisonFrame[];
 data_quality:{first_bar?:number;stale:boolean;count:number;issues:string[]};
 capabilities:Record<string,boolean>;
 pens:LockedLeg[];segments:LockedLeg[];centers:LockedCenter[];
 levels:{level:number;centers:LockedCenter[]}[];
 fractals:{time:number;price:number;top:boolean;first_seen_at:number;known_bar:number}[];
 divergences:{auxiliary?:{sma5_10_area:number;base_sma5_10_area:number;dif_zero_bar:number|null;hist_zero_bar:number|null;dea_zero_bar:number|null};dif:number;base_dif:number;time:number;price:number;known_bar:number;trend:boolean;side:'top'|'bottom';area:number;base:number;ratio:number;from:number;to:number;start:number}[];
 signals:{parent_time?:number|null;fractal_first_seen_at?:number;first_seen_at:number;center:number;invalidation:number;time:number;price:number;kind:string;state:'confirmed'|'invalid'|'stale'|'unverified';known_bar:number;invalidated_at:number|null}[];
};
// Display only. Follow the server pivot and the opposite live wick without
// writing either point to the confirmed legs, centers or signal history.
export function pendingPath(a:ChanAnalysis,bars:readonly ChanCandle[]){
 const locked=a.pens.at(-1),pivot=a.tail;
 if(!locked||!pivot||pivot.state!=='pending'||pivot.time<=locked.to||
    pivot.top!==(locked.p1<locked.p0)||a.data_quality?.stale)return [];
 const points=[{time:locked.to,price:locked.p1,top:!pivot.top},
               {time:pivot.time,price:pivot.price,top:pivot.top}];
 let i=bars.length-1;
 while(i>=0&&bars[i].time>pivot.time)i--;
 if(i<0||bars[i].time!==pivot.time)return [];
 if((pivot.top?bars[i].high:bars[i].low)!==pivot.price)return [];
 let turn=points[1],opposite:typeof turn|undefined;
 for(i++;i<bars.length;i++){
  const {time,high,low}=bars[i];
  // A newer extreme supersedes the *preview* only. Never infer the order
  // of two wicks in the same candle.
  if(pivot.top?high>turn.price:low<turn.price){
   turn={time,price:pivot.top?high:low,top:pivot.top};
   opposite=undefined;
  }else if(pivot.top?low<(opposite??turn).price:high>(opposite??turn).price){
   opposite={time,price:pivot.top?low:high,top:!pivot.top};
  }
 }
 points[1]=turn;
 if(opposite)points.push(opposite);
 return points;
}

export function selectedLevels(analysis:ChanAnalysis,level:unknown){
 const higher=analysis.levels.filter(l=>l.level>=1);
 if(!level)return [{level:0,centers:analysis.centers},...higher];
 return level===-1?higher:higher.filter(l=>l.level===level);
}
export function chanCaption(opts:ChanOptions,data:{analysis?:ChanAnalysis;strokes:unknown[];stale:boolean}){
 const mode=chanMode(opts);
 if(mode==='reference')return data.stale?'缠论 · 缓存行情':data.strokes.length?'':'缠论 · 暂无成笔';
 const a=data.analysis;
 if(!a)return '缠论 · 服务未返回确认结构';
 const prefix='缠论 · '+modeLabels[mode];
 if(data.stale||a.data_quality?.stale)return prefix+' · 缓存行情';
 const layers=mode==='recursive'&&opts.centers!==false?selectedLevels(a,opts.centerLevel):[];
 const counts=layers.map(l=>(l.level?'L'+l.level:'笔')+'中枢 '+l.centers.length);
 if(mode==='recursive'&&opts.centers!==false&&!layers.some(l=>l.level>0&&l.centers.length))
  counts.push((Number(opts.centerLevel)>0?'L'+opts.centerLevel:'高层')+' 暂无确认中枢');
 const note=opts.chanContext&&a.multi_timeframe?.length?' · 区间内 '+a.multi_timeframe.map(frameSummary).join(' / '):'';
 return prefix+(a.pens.length?' · '+a.pens.length+' 笔':' · 等待锁笔')+(counts.length?' · '+counts.join(' / '):'')+note;
}

export type ComparisonFrame={
 period:string;status:'observed'|'insufficient'|'unavailable'|'incompatible';as_of?:number;
 interval?:[number,number];inside_pens?:LockedLeg[];inside_signals?:ChanAnalysis['signals'];
 last_pen?:LockedLeg;last_center?:LockedCenter;last_segment?:LockedLeg;
};
export function frameSummary(frame:ComparisonFrame){
 const prefix=frame.period+' ';
 if(frame.status!=='observed')return prefix+({insufficient:'证据不足',unavailable:'行情不可用',incompatible:'口径不同'})[frame.status];
 const strokes=frame.inside_pens??[],last=strokes.at(-1);
 return prefix+strokes.length+' 笔'+(last?(last.p1>last.p0?' ↑':' ↓'):'');
}
