import { compute, type Bar, type Indicator } from './indicators';
import { indicatorEngine } from './indicatorMath';
import { advancedParams } from './advancedCatalog';
import { prepareSixPulsePrice, sixPulsePriceLevels } from './sixpulseLevels';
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
};
export type PlanSource = keyof typeof planSources;
type TrendAnchors = {time1:number; price1:number; time2:number; price2:number};
export function validTrendAnchors(p: Record<string, unknown>): p is TrendAnchors {
  return Object.keys(p).length === 4 && ['time1','time2','price1','price2'].every(k =>
    typeof p[k] === 'number' && Number.isFinite(p[k]) && Number(p[k]) > 0) &&
    Number.isSafeInteger(p.time1) && Number.isSafeInteger(p.time2) &&
    Number(p.time1) < Number(p.time2) && Number(p.time2) <= 8640000000000;
}
export type PlanCondition = {
  id: string;
  source: PlanSource;
  period: PlanPeriod;
  signal: 'reds' | 'greens' | 'above' | 'below' | 'bullish' | 'bearish';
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
  const inherited = indicators.find(
    (item) => item.name === source || (source === 'SIXPULSE' && item.name === 'SIXPULSE_SIGNAL'),
  );
  let original: Record<string, any> = {};
  try {
    original = JSON.parse(inherited?.params || '{}');
  } catch {
    /* Defaults also support a partially edited chart indicator. */
  }
  if (!original || typeof original !== 'object' || Array.isArray(original)) original = {};
  const params: Record<string, unknown> = {};
  if (source === 'SIXPULSE') {
    try {
      Object.assign(params, advancedParams('SIXPULSE', original));
    } catch {
      Object.assign(params, advancedParams('SIXPULSE', {}));
    }
  }
  if (['SMA', 'EMA'].includes(source))
    params.period = original.period ?? (original.periods?.includes(20) ? 20 : original.periods?.[0]) ?? 20;
  if (source === 'BOLL')
    Object.assign(params, { period: original.period ?? 20, stddev: original.stddev ?? 2 });
  if (source === 'BBI') params.periods = original.periods ?? [3, 6, 12, 24];
  if (source === 'VWAP') params.reset = original.reset ?? 'session';
  if (source === 'RSI') params.period = original.period ?? 14;
  if (source === 'MACD')
    Object.assign(params, {
      fast: original.fast ?? 12,
      slow: original.slow ?? 26,
      signal: original.signal ?? 9,
    });
  return {
    id: requestId(),
    source,
    period,
    signal:
      source === 'SIXPULSE'
        ? exit
          ? 'greens'
          : 'reds'
        : source === 'MACD'
          ? exit
            ? 'bearish'
            : 'bullish'
          : exit
            ? 'below'
            : 'above',
    threshold: source === 'SIXPULSE' ? (exit ? 3 : 6) : source === 'RSI' ? 50 : 0,
    line: source === 'BOLL' ? 'mid' : 'main',
    params,
    confirmation: 'close',
  };
}

export function newPlanDetails(
  period: PlanPeriod,
  mode: PlanDetails['mode'] = 'regular',
  indicators: Indicator[] = [],
): PlanDetails {
  return {
    version: 1,
    strategy: 'indicator',
    structure_mode: 'auto',
    title: '',
    entry: { join: 'all', items: [newPlanCondition('SIXPULSE', period, false, indicators)] },
    exit: { join: 'any', items: [newPlanCondition('SIXPULSE', period, true, indicators)] },
    entry_note: '',
    exit_note: '',
    notes: '',
    mode,
    references: [],
    levels: {...emptyPlanLevels},
    author: 'manual',
    risk: {
      entry_price: null,
      qty: null,
      budget: null,
      max_position_percent: null,
      defense_source: '手动填写',
      note: '',
    },
  };
}

export function conditionLabel(condition: PlanCondition): string {
  const prefix = periodNames[condition.period] + ' · ';
  if (condition.source === 'TREND')
    return prefix + (condition.signal === 'above' ? '突破趋势线' : '跌破趋势线') +
      (validTrendAnchors(condition.params) ? `（${condition.params.price1} → ${condition.params.price2}）` : '');
  if (condition.source === 'SIXPULSE')
    return prefix + `六脉至少 ${condition.threshold} ${condition.signal === 'reds' ? '红' : '绿'}`;
  if (condition.source === 'MACD')
    return prefix + `MACD ${condition.signal === 'bullish' ? 'DIF ≥ DEA' : 'DIF ≤ DEA'}`;
  if (condition.source === 'RSI')
    return (
      prefix +
      `RSI${condition.params.period || 14} ${condition.signal === 'above' ? '≥' : '≤'} ${condition.threshold}`
    );
  if (condition.source === 'PRICE')
    return prefix + `价格 ${condition.signal === 'above' ? '≥' : '≤'} ${condition.threshold}`;
  const band =
    condition.source === 'BOLL'
      ? { upper: '上轨', mid: '中轨', lower: '下轨', main: '' }[condition.line]
      : '';
  const period = ['SMA', 'EMA'].includes(condition.source) ? String(condition.params.period || 20) : '';
  return (
    prefix +
    `${condition.signal === 'above' ? '站上' : '跌破'} ${planSources[condition.source]}${period}${band}`
  );
}

function latestValue(values: Record<string, (number | null)[]>, line: string): number | null {
  const value = values[line]?.at(-1);
  return value != null && Number.isFinite(value) ? value : null;
}

function loadPlanBars(bars: Bar[], reset?: unknown) {
  const engine = indicatorEngine();
  const ptr = engine.plan_bars(bars.length);
  const input = new Float64Array(engine.memory.buffer, ptr, bars.length * 6);
  let previous: string | undefined = '';
  bars.forEach((bar, i) => {
    const offset = i * 6;
    const key = reset === 'never' ? 'all' : reset === 'day' ? bar.trade_date : bar.session_date;
    input[offset] = bar.time;
    input[offset + 1] = bar.close;
    input[offset + 2] = bar.high;
    input[offset + 3] = bar.low;
    input[offset + 4] = bar.volume ?? NaN;
    input[offset + 5] = Number(key !== previous);
    previous = key;
  });
  return engine;
}

// Keep the chart's JSON parameter and line-name contract at the browser boundary.
function estimateFormula(condition: PlanCondition): {kind: number; periods: number[]; scale?: number; reset?: unknown} | null {
  if (condition.source === 'PRICE') return {kind: 0, periods: []};
  const params = JSON.parse(JSON.stringify(condition.params));
  if (!params || typeof params !== 'object' || Array.isArray(params)) throw Error('指标参数 JSON 无效');
  const period = Math.max(1, Number(params.period) || 14);
  switch (condition.source) {
    case 'SMA':
    case 'EMA': {
      const kind = condition.source === 'SMA' ? 1 : 2;
      const prefix = kind === 1 ? 'MA' : 'EMA';
      if (params.periods === undefined && params.period === undefined) params.periods = [5,10,20];
      if (params.periods === undefined) return condition.line === 'main' ? {kind, periods:[period]} : null;
      if (!Array.isArray(params.periods) || !params.periods.length || params.periods.length > 12 ||
          params.periods.some((p: number) => !Number.isInteger(p) || p < 1 || p > 2000))
        throw Error('均线周期须为 1–2000 的整数，最多 12 条');
      const selected = params.periods.find((p: number) => prefix + p === condition.line);
      return selected === undefined ? null : {kind, periods:[selected]};
    }
    case 'BBI': {
      const periods = (params.periods || [3,6,12,24]).map((p: number) => Math.max(1,p));
      return condition.line === 'main' ? {kind:3, periods} : null;
    }
    case 'BOLL': {
      const kind = {mid:4, upper:5, lower:6, main:0}[condition.line];
      return kind ? {kind, periods:[period], scale:Number(params.stddev) || 2} : null;
    }
    case 'MACD': return {kind:7, periods:[Number(params.fast)||12, Number(params.slow)||26, Number(params.signal)||9]};
    case 'RSI': return condition.line === 'main' ? {kind:8, periods:[period]} : null;
    case 'VWAP': return condition.line === 'main' ? {kind:9, periods:[], reset:params.reset} : null;
    default: return null;
  }
}

export function estimatePlanCondition(bars: Bar[], condition: PlanCondition, tick = 0.01): PlanEstimate {
  const last = bars.at(-1);
  const empty = { price: null, value: null, met: null, bar_time: last?.time ?? 0, note: '历史数据不足' };
  if (!last) return empty;
  if (condition.source === 'TREND') {
    const p = condition.params;
    if (!validTrendAnchors(p)) return {...empty, note:'请选择趋势线'};
    const engine = loadPlanBars(bars);
    const ptr = engine.plan_trend(p.time1, p.price1, p.time2, p.price2, condition.signal === 'above');
    const [status, price, met] = new Float64Array(engine.memory.buffer, ptr, 3);
    if (status === 0) return {...empty, note:'需要覆盖两个锚点及之后的 K 线'};
    if (status === 1) return {...empty, note:'趋势线超出有效价格范围'};
    return {price, value:last.close, met:Boolean(met), bar_time:last.time, note:'按相邻两根 K 线各自的线位判断穿越'};
  }
  if (condition.source === 'SIXPULSE') {
    const params = advancedParams('SIXPULSE', condition.params)!;
    const prepared = prepareSixPulsePrice(bars, params);
    if (!prepared) return empty;
    const red = condition.signal === 'reds',
      votes = prepared.evaluate(last.close).votes;
    if (sixPulseRows.some((name) => votes[name] === null)) return empty;
    const value = sixPulseRows.filter((name) => votes[name] === Number(red)).length;
    const levels = sixPulsePriceLevels(bars, params, tick, [[red, condition.threshold, '条件']]);
    return {
      price: levels.find((level) => level.emphasis.includes('条件'))?.price ?? null,
      value,
      met: value >= condition.threshold,
      bar_time: last.time,
      note: '当前 K 线转色试算',
    };
  }
  const formula = estimateFormula(condition);
  if (!formula) return empty;
  const engine = loadPlanBars(bars, formula.reset);
  const params = engine.plan_periods(formula.periods.length);
  new Float64Array(engine.memory.buffer, params, formula.periods.length).set(formula.periods);
  const above = condition.signal === 'above' || condition.signal === 'bullish';
  const ptr = engine.plan_estimate(formula.kind, formula.scale ?? 0, tick, condition.threshold, above);
  if (!ptr) return empty;
  const [price, value, met] = new Float64Array(engine.memory.buffer, ptr, 3);
  return {
    price: Number.isNaN(price) ? null : price,
    value, met: Boolean(met), bar_time: last.time,
    note: Number.isNaN(price) ? '当前参数下无独立触发价' : '当前 K 线触发试算',
  };
}

// Up to eight decimal places match the editor's supported price precision.
export const planPrice = (value: number) => Number(value.toFixed(8));

// Keep sub-tick values distinguishable while shortening calculated prices on screen.
export function displayPlanPrice(value: number | null | undefined): string {
  if (value == null) return '—';
  const magnitude = Math.abs(value);
  const digits = magnitude > 0 && magnitude < 0.0001 ? Math.min(8, -Math.floor(Math.log10(magnitude)) + 1) : 4;
  const text = value.toFixed(digits).replace(/\.?0+$/, '');
  return text === '-0' ? '0' : text;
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
  const last = bars.at(-1);
  if (!last) return [];
  const rows: (PlanReference & {condition?: PlanCondition})[] = [];
  const add = (label: string, price: number | null, condition?: PlanCondition) => {
    if (price !== null && Number.isFinite(price) && price > 0)
      rows.push({ label, price: planPrice(price), period, bar_time: last.time, ...(condition && {condition}) });
  };
  for (const [red, required, label] of [
    [true, 6, '六脉六红 · 试算价'],
    [false, 3, '六脉三绿 · 试算价'],
    [false, 6, '六脉六绿 · 试算价'],
  ] as const) {
    const condition = newPlanCondition('SIXPULSE', period, !red, indicators);
    condition.threshold = required;
    add(label, estimatePlanCondition(bars, condition).price, condition);
  }
  const boll = newPlanCondition('BOLL', period, false, indicators);
  const band = compute(bars, 'BOLL', JSON.stringify(boll.params));
  for (const [line, label] of [['upper', '布林上轨'], ['mid', '布林中轨'], ['lower', '布林下轨']] as const)
    add(label + ' · 当前线位', latestValue(band, line), {...boll, line});
  for (const source of ['SMA', 'EMA', 'BBI', 'VWAP'] as const) {
    const condition = newPlanCondition(source, period, false, indicators);
    const label = planSources[source] + (['SMA', 'EMA'].includes(source) ? condition.params.period : '');
    add(label + ' · 当前线位', latestValue(compute(bars, source, JSON.stringify(condition.params)), 'main'), condition);
  }
  if (bars.length >= 21) add('前 20 根低点', Math.min(...bars.slice(-21, -1).map((bar) => bar.low)));
  if (bars.length >= 14) {
    const atr = latestValue(compute(bars, 'ATR', '{"period":14}'), 'main');
    if (atr !== null) add('入场参考 − 2×ATR14', (entry ?? last.close) - 2 * atr);
  }
  return rows;
}

export function followedDefense(bars: Bar[], rule: NonNullable<PlanRisk['defense_reference']>, entry: number | null) {
  if (!bars.length) return null;
  const c = rule.condition;
  if (c) {
    const value = c.source === 'SIXPULSE' ? estimatePlanCondition(bars, c).price :
      latestValue(compute(bars, c.source, JSON.stringify(c.params)), c.line);
    return value === null ? null : planPrice(value);
  }
  return planReferencePrices(bars, rule.period, entry).find(row => row.label === rule.label)?.price ?? null;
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
