import {planAnchors,planDraftModel} from './planDraftModel';
import { compute, type Bar, type Indicator } from './indicators';
import { indicatorEngine } from './indicatorMath';
import {workspaceView} from './workspaceModel';
import { advancedDefaults, advancedParams } from './advancedCatalog';
import { prepareSixPulsePrice } from './sixpulseLevels';
import { sixPulseRows } from './sixpulse';
import { periodNames, requestId, type PlanPeriod } from './tradeBookClient';

export const planSources = {
  SIXPULSE: '六脉共振',
  BOLL: '布林带',
  SMA: 'MA 均线',
  EMA: 'EMA 均线',
  BBI: 'BBI',
  VWAP: 'VWAP',
  MACD: 'MACD',
  RSI: 'RSI',
  PRICE: '指定价格',
  TREND: '趋势线',
  CHANLUN: '缠论结构',
};
export type PlanSource = keyof typeof planSources;
type TrendAnchors = {time1:number; price1:number; time2:number; price2:number};
export function validTrendAnchors(p: Record<string, unknown>): p is TrendAnchors {
  return planAnchors(p);
}
export type PlanCondition = {
  id: string;
  source: PlanSource;
  period: PlanPeriod;
  signal: 'reds' | 'greens' | 'above' | 'below' | 'bullish' | 'bearish' | 'B1' | 'B2' | 'B2S' | 'B3' | 'S1' | 'S2' | 'S2S' | 'S3' | 'B1_LOCKED' | 'B2_LOCKED' | 'B2S_LOCKED' | 'B3_LOCKED' | 'S1_LOCKED' | 'S2_LOCKED' | 'S2S_LOCKED' | 'S3_LOCKED' | 'DIV_TOP_LOCKED' | 'DIV_BOTTOM_LOCKED' | 'TREND_TOP_LOCKED' | 'TREND_BOTTOM_LOCKED' | 'RANGE_TOP_LOCKED' | 'RANGE_BOTTOM_LOCKED';
  threshold: number;
  line: 'main' | 'upper' | 'mid' | 'lower';
  params: Record<string, unknown>;
  confirmation: 'close' | 'live';
};
export type PlanConditions = { join: 'all' | 'any'; items: PlanCondition[] };
export type PlanRisk = {
  entry_price: number | null;
  qty: number | null;
  budget: number | null;
  max_position_percent: number | null;
  defense_source: string;
  defense_reference?: { period: PlanPeriod; label: string; condition?: PlanCondition | null } | null;
  note: string;
};
export type PlanReference = { label: string; price: number; period: PlanPeriod; bar_time: number };
export type PlanLevels = {
  previous_high: number | null; previous_low: number | null;
  platform_high: number | null; platform_low: number | null;
  gap_up: number | null; gap_down: number | null; take_profit: number | null;
};
export const emptyPlanLevels: PlanLevels = {
  previous_high: null, previous_low: null, platform_high: null, platform_low: null,
  gap_up: null, gap_down: null, take_profit: null,
};
export type PlanDetails = {
  version: 1;
  strategy?: 'indicator' | 'limit_up' | 'news' | 'other';
  tracking_period?: PlanPeriod | null;
  structure_mode?: 'auto' | 'manual';
  title: string;
  entry: PlanConditions;
  exit: PlanConditions;
  entry_note: string;
  exit_note: string;
  notes: string;
  risk: PlanRisk;
  levels?: PlanLevels;
  mode: 'regular' | 'extended' | 'all';
  references: PlanReference[];
  author: 'manual' | 'agent';
};
export type PlanEstimate = {
  price: number | null;
  value: number | null;
  met: boolean | null;
  bar_time: number;
  note: string;
};

export function newPlanCondition(
  source: PlanSource,
  period: PlanPeriod,
  exit = false,
  indicators: Indicator[] = [],
): PlanCondition {
  const index=workspaceView<number|null>('plan_inheritance',{source,names:indicators.map(item=>item.name)});
  let original:Record<string,any>={};
  if(index!==null){
    try{
      const value=JSON.parse(indicators[index].params);
      if(value&&typeof value==='object'&&!Array.isArray(value))original=value;
    }catch{ /* Keep defaults while the chart indicator is being edited. */ }
  }
  const defaults=planDraftModel<{six:boolean;average:boolean;signal:PlanCondition['signal'];threshold:number;
    line:PlanCondition['line'];fields:[string,unknown][]}>('defaults',{source,exit});
  const fields=defaults.six?Object.entries(advancedDefaults.SIXPULSE):defaults.fields;
  const periods=defaults.average?original.periods:undefined;
  // Keep arbitrary nested user values in JS; send only the numeric fields
  // needed for validation and the public field names needed for inheritance.
  const numeric=(value:unknown)=>typeof value==='number'?value:null;
  const pulse=defaults.six?Object.fromEntries(fields.filter(([key])=>Object.hasOwn(original,key))
    .map(([key])=>[key,numeric(original[key])])):undefined;
  const selection=workspaceView<{error:string}|{choices:('original'|'first'|'default')[]}>('plan_inheritance',{
    fields,six:defaults.six,average:defaults.average,
    present:fields.map(([key])=>key).filter(key=>original[key]!=null),
    pulse,hasFirst:periods?.[0]!=null,
    periods:Array.isArray(periods)?periods.map(numeric):typeof periods==='string'?
      periods.replace(/[\ud800-\udfff]/g,'_'):periods==null?null:false,
  });
  if('error' in selection)throw new TypeError(selection.error);
  const params:Record<string,unknown>={};
  fields.forEach(([key,fallback],i)=>{
    const choice=selection.choices[i];
    params[key]=choice==='original'?original[key]:choice==='first'?periods[0]:fallback;
  });
  return {id:requestId(),source,period,signal:defaults.signal,threshold:defaults.threshold,line:defaults.line,params,confirmation:'close'};
}

export function newPlanDetails(
  period: PlanPeriod,
  mode: PlanDetails['mode'] = 'regular',
  indicators: Indicator[] = [],
): PlanDetails {
  const draft=planDraftModel<PlanDetails>('details');
  draft.entry.items.push(newPlanCondition('SIXPULSE',period,false,indicators));
  draft.exit.items.push(newPlanCondition('SIXPULSE',period,true,indicators));
  draft.mode=mode;
  draft.levels={...emptyPlanLevels};
  return draft;
}

export function conditionLabel(condition: PlanCondition): string {
  const {source,params,signal,line}=condition;
  const anchors=source==='TREND'&&validTrendAnchors(params);
  return planDraftModel<string>('label',{source,signal,line,period:String(periodNames[condition.period]),
    label:String(planSources[source]),threshold:String(condition.threshold),anchors,
    price1:anchors?String(params.price1):undefined,price2:anchors?String(params.price2):undefined,
    rsi:source==='RSI'?String(params.period||14):undefined,
    average:source==='SMA'||source==='EMA'?String(params.period||20):undefined});

}

function latestValue(values: Record<string, (number | null)[]>, line: string): number | null {
  const value = values[line]?.at(-1);
  return value != null && Number.isFinite(value) ? value : null;
}

type ResetField='trade_date'|'session_date'|null;
function loadPlanBars(bars: Bar[], resetField?: ResetField) {
  const engine = indicatorEngine();
  const ptr = engine.plan_bars(bars.length);
  const input = new Float64Array(engine.memory.buffer, ptr, bars.length * 6);
  bars.forEach((bar, i) => {
    const offset = i * 6;
    input[offset] = bar.time;
    input[offset + 1] = bar.close;
    input[offset + 2] = bar.high;
    input[offset + 3] = bar.low;
    input[offset + 4] = bar.volume ?? NaN;
    input[offset + 5] = Number(!!resetField && (i===0 || bar[resetField]!==bars[i-1][resetField]));
  });
  return engine;
}

type Formula =
  | {kind:number;periods:number[];above:boolean;scale?:number;resetField?:ResetField}
  | {kind:'trend';above:boolean}
  | {kind:'anchors'}
  | {kind:'pulse';red:boolean;levels:boolean};

function estimateFormula({source,line,signal,params}: PlanCondition, tick:number): Formula|null {
  const fields = source==='TREND' ? {anchors:validTrendAnchors(params)} :
    source==='SIXPULSE' ? {tick} : {params,numbers:{
      ...Object.fromEntries(['period','fast','slow','signal','stddev'].map(key=>[key,Number(params?.[key])])),
      periods:Array.isArray(params?.periods)?params.periods.map(Number):undefined,
    }};
  const recipe=planDraftModel<Formula|{error:string}|null>('formula',{source,line,signal,...fields});
  if(recipe && 'error' in recipe)throw Error(recipe.error);
  return recipe;
}

// Keep unrounded kernel values, including signed zero, out of the JSON bridge.
function planEstimate(time:number,state='empty',price=NaN,value=NaN,met=0,status?:number):PlanEstimate {
  const result=planDraftModel<{ready:boolean;price:boolean;note:string}>('estimate_status',
    {state,status,hasPrice:!Number.isNaN(price)});
  return {price:result.price?price:null,value:result.ready?value:null,met:result.ready?Boolean(met):null,
    bar_time:time,note:result.note};
}

export function estimatePlanCondition(bars: Bar[], condition: PlanCondition, tick = 0.01): PlanEstimate {
  const last = bars.at(-1);
  if (!last) return planEstimate(0);
  if(condition.source==='CHANLUN')return {met:null,price:null,value:null,bar_time:last.time,note:condition.signal.endsWith('_LOCKED')?'按本周期收盘判断，仅在信号首次锁定的 K 线触发，暂不推算触发价。':'启用计划监控后按本周期笔判断，最近反向笔形成后检查候选，暂不推算触发价。'};
  const formula = estimateFormula(condition,tick);
  if (!formula) return planEstimate(last.time);
  if (formula.kind === 'anchors') return planEstimate(last.time,'anchors');
  if (formula.kind === 'trend') {
    const p = condition.params as TrendAnchors;
    const engine = loadPlanBars(bars);
    const ptr = engine.plan_trend(p.time1, p.price1, p.time2, p.price2, formula.above);
    const [status, price, met] = new Float64Array(engine.memory.buffer, ptr, 3);
    return planEstimate(last.time,'trend',price,last.close,met,status);
  }
  if (formula.kind === 'pulse') {
    const params = advancedParams('SIXPULSE', condition.params)!;
    const prepared = prepareSixPulsePrice(bars, params);
    if (!prepared) return planEstimate(last.time);
    const {red} = formula, votes = prepared.evaluate(last.close).votes;
    const levels = formula.levels ? prepared.levels(tick,[[red,condition.threshold,'条件']]) : [];
    return planDraftModel<PlanEstimate|null>('pulse',{
      red,threshold:condition.threshold,time:last.time,votes:sixPulseRows.map(name=>votes[name]),levels,
    })??planEstimate(last.time);
  }
  const engine = loadPlanBars(bars, formula.resetField);
  const params = engine.plan_periods(formula.periods.length);
  new Float64Array(engine.memory.buffer, params, formula.periods.length).set(formula.periods);
  const ptr = engine.plan_estimate(formula.kind, formula.scale ?? 0, tick, condition.threshold, formula.above);
  if (!ptr) return planEstimate(last.time);
  const [price, value, met] = new Float64Array(engine.memory.buffer, ptr, 3);
  return planEstimate(last.time,'formula',price,value,met);
}

// Up to eight decimal places match the editor's supported price precision.
export const planPrice = (value: number) => Number(value.toFixed(8));

// Keep sub-tick values distinguishable while shortening calculated prices on screen.
export function displayPlanPrice(value: number | null | undefined): string {
  if(value!=null&&!Number.isFinite(value))return String(value);
  return planDraftModel<string>('price_text',{value});
}

export const structureLabels = {
  previous_high: '前高', previous_low: '前低',
  platform_high: '震荡平台上沿', platform_low: '震荡平台下沿',
};

export function structureReferences(bars: Bar[], period: PlanPeriod): PlanReference[] {
  const recent = bars.slice(-61);
  const engine = loadPlanBars(recent);
  const ptr = engine.plan_structure();
  const values = new Float64Array(engine.memory.buffer, ptr, 8);
  return Object.values(structureLabels).flatMap((label, i) => {
    const index = values[i * 2 + 1];
    return Number.isNaN(index) ? [] : [{label, price: planPrice(values[i * 2]), period, bar_time: recent[index].time}];
  });
}

export function planReferencePrices(
  bars: Bar[],
  period: PlanPeriod,
  entry: number | null,
  indicators: Indicator[] = [],
): (PlanReference & { condition?: PlanCondition })[] {
  return referenceRows(bars,period,entry,indicators);
}

function referenceRows(bars:Bar[],period:PlanPeriod,entry:number|null,indicators:Indicator[],wanted?:string) {
  const last = bars.at(-1);
  if (!last) return [];
  type ReferenceSpec={source:Exclude<PlanSource,'SIXPULSE'>;lines:[PlanCondition['line'],string][];period?:boolean};
  type Inputs={specs:ReferenceSpec[];lowRange:[number,number];atr:string|null;tick:number;targets:[boolean,number,string][]};
  const inputs=planDraftModel<Inputs>('references',{count:bars.length});
  const rows:{label:string;price?:number|null;condition:PlanCondition;line?:boolean;suffix?:string}[]=[];
  for(const [red,threshold,label] of inputs.targets){
    const condition=newPlanCondition('SIXPULSE',period,!red,indicators);
    condition.threshold=threshold;
    rows.push({label,condition});
  }
  // Evaluate all pulse thresholds on a single WASM forecast. Keep independent
  // condition objects for persisted references, even when prices coincide.
  const params=advancedParams('SIXPULSE',rows[0].condition.params)!;
  const prepared=prepareSixPulsePrice(bars,params);
  const votes=prepared?.evaluate(last.close).votes;
  const levels=prepared?.levels(inputs.tick,inputs.targets);
  for(const spec of inputs.specs){
    const condition=newPlanCondition(spec.source,period,false,indicators);
    const series=compute(bars,spec.source,JSON.stringify(condition.params));
    for(const [line,label] of spec.lines){
      rows.push({label,line:true,suffix:spec.period?String(condition.params.period):'',
        price:latestValue(series,line),condition:{...condition,line}});
    }
  }
  const prices=planDraftModel<[string,number,number|null][]>('reference_prices',{
    rows:rows.map(({condition,...row})=>row),entry,hasEntry:entry!=null,close:last.close,wanted,
    votes:votes&&sixPulseRows.map(name=>votes[name]),levels,
    lows:bars.slice(...inputs.lowRange).map(bar=>bar.low),
    atr:inputs.atr?latestValue(compute(bars,'ATR',inputs.atr),'main'):null,
  });
  return prices.map(([label,price,index])=>({
    label,price:planPrice(price),period,bar_time:last.time,...(index===null?{}:{condition:rows[index].condition}),
  }));
}

export function followedDefense(bars: Bar[], rule: NonNullable<PlanRisk['defense_reference']>, entry: number | null) {
  const c=rule.condition;
  const follow=planDraftModel<'trigger'|'line'|'label'|null>('follow',{
    count:bars.length,condition:!!c,source:c?.source,
  });
  if(follow==='label'){
    // A missing imported label must not act like an unfiltered lookup.
    if(typeof rule.label!=='string')return null;
    return referenceRows(bars,rule.period,entry,[],rule.label)[0]?.price??null;
  }
  if(!follow||!c)return null;
  const value=follow==='trigger'?estimatePlanCondition(bars,c).price:
    latestValue(compute(bars,c.source,JSON.stringify(c.params)),c.line);
  return value===null?null:planPrice(value);
}

export function planRiskValues(
  entry: number | null,
  defense: number | null,
  qty: number | null,
  budget: number | null,
) {
  const engine = indicatorEngine();
  const present = Number(entry !== null) | Number(defense !== null) << 1 |
    Number(qty !== null) << 2 | Number(budget !== null) << 3;
  const ptr = engine.plan_risk(entry ?? 0, defense ?? 0, qty ?? 0, budget ?? 0, present);
  const [valid, share, hasLoss, loss, percent, overBudget] = new Float64Array(engine.memory.buffer, ptr, 6);
  return {perShare: valid ? share : null, loss: hasLoss ? loss : null, percent: valid ? percent : null, overBudget: Boolean(overBudget)};
}

export type RiskDraft={entry:number;stop:number;target:number;qty:number|null;budget:number|null};
export function rewardRisk(d:RiskDraft,short=false){
 const engine=indicatorEngine();
 const ptr=engine.reward_risk(d.entry,d.stop,d.target,d.qty??0,d.budget??0,short);
 if(!ptr)return null;
 const [ratio,loss,gain,shares]=new Float64Array(engine.memory.buffer,ptr,4);
 return {ratio,loss,gain,shares};
}
