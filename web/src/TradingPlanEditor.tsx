import {rewardRisk,type RiskDraft} from './tradePlanAnalysis';
import {candidateGroups,planAvailability,planFields} from './planCandidates';
import {sessionBars} from './chartFeed';
import { createPlanOperations, planDraftModel } from './planDraftModel';
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type FormEvent } from 'react';
import { ChartNoAxesCombined, Check, Copy, Newspaper, Pencil, RefreshCw, Save, WandSparkles, Zap } from 'lucide-react';
import type { Bar, Indicator } from './indicators';
import type { ReviewMarket } from './reviewClient';
import {
  displayTime,
  ledgerRequest,
  ledgerSymbol,
  periodNames,
  requestId,
  statusNames,
  type Plan,
  type PlanPeriod,
  type RecordTarget,
} from './tradeBookClient';
import {
  conditionLabel,
  followedDefense,
  emptyPlanLevels,
  estimatePlanCondition,
  newPlanDetails,
  planReferencePrices,
  planRiskValues,
  planPrice,
  displayPlanPrice,
  structureLabels,
  structureReferences,
  planSources,
  type PlanDetails,
  type PlanEstimate,
  type PlanRisk,
  type PlanLevels,
} from './tradePlanAnalysis';
import FillHistory, {recordDeliveryError} from './FillHistory';
import PlanConditionsEditor from './PlanConditionsEditor';
import {PlanFibonacci} from './FibonacciLevels';
import './trade-plans.css';

import StockWatchDialog,{type TradeWatch} from './StockWatchDialog';
type FillFields = Partial<Record<'title'|'entry_note'|'exit_note'|'risk_note'|'size'|'defense_source',string>
  & Record<'entry_price'|'stop'|'take_profit',number>>;
type Coverage = {period:PlanPeriod; mode:string; count:number; last:number|null; stale:boolean; issue?:string|null};
type FillContext = {period:PlanPeriod; symbol:string; coverage:Coverage[]};
type Draft = {
  autofilled?: FillFields;
  fillContext?: FillContext;
  symbol: string;
  period: PlanPeriod;
  side: 'BUY' | 'SELL';
  status: Plan['status'];
  size: string;
  stop: number | null;
  details: PlanDetails;
};
type Props = {
  market: ReviewMarket;
  symbol: string;
  period?: PlanPeriod;
  mode?: PlanDetails['mode'];
  indicators?: Indicator[];
  initialBars?: Bar[];
  measured?: RiskDraft;
  limitUp?: boolean;
  plan?: Plan;
  onSaved: (target: RecordTarget) => void;
  onCancel: () => void;
  onBusyChange?: (busy: boolean) => void;
  onContextChange?: (chart:{symbol:string;period:PlanPeriod})=>void;
};
const noIndicators: Indicator[] = [];
const noBars: Bar[] = [];
const entryStrategies = {
  indicator: { label: '指标条件', icon: ChartNoAxesCombined, field: '入场理由补充', placeholder: '写下你为什么想做这笔交易，也可以只写文字理由。' },
  limit_up: { label: '打板（首封 / 回封）', icon: Zap, field: '首封 / 回封参与条件', placeholder: '首封还是回封？记录封板时间、开板次数、板块跟随等要求。' },
  news: { label: '新闻驱动', icon: Newspaper, field: '新闻触发条件', placeholder: '例如：等公司发布订单公告，核实客户和合同金额后再考虑入场。' },
  other: { label: '其他', icon: Pencil, field: '自定义入场条件', placeholder: '写下要观察什么，以及什么情况出现时考虑入场。' },
} as const;
type EntryStrategy = keyof typeof entryStrategies;
const optionalNumber = (value: string) => (value === '' ? null : Number(value));
const amount = (value: number | null) =>
  value === null
    ? '待定'
    : value.toLocaleString('zh-CN', { minimumFractionDigits: 2, maximumFractionDigits: 4 });

export default function TradingPlanEditor(props: Props) {
  // A different ledger record owns a separate draft and request lifecycle.
  return <PlanEditor key={JSON.stringify([props.market,props.plan?.id])} {...props}/>;
}

function PlanEditor({
  market,
  symbol,
  period = '1d',
  mode = 'regular',
  indicators = noIndicators,
  measured, initialBars = noBars,
  limitUp = false,
  plan: loadedPlan,
  onSaved,
  onCancel,
  onBusyChange,
  onContextChange,
}: Props) {
  // The draft, cache and update request must refer to the same base version.
  const [plan] = useState(loadedPlan);
  const [operations] = useState(createPlanOperations);
  const keyFor = (symbol:string,period:PlanPeriod) =>
    planDraftModel<string>('storage_key',{market,id:plan?.id,symbol,period,limitUp});
  const [initial] = useState(() => {
    const code = plan?.symbol || symbol;
    const frame = plan?.period || period;
    let cached: unknown;
    try {
      cached = JSON.parse(localStorage.getItem(keyFor(code,frame)) || 'null');
    } catch {
      /* Saving to NAS remains available when browser storage is unavailable. */
    }
    const initial = planDraftModel<{value: Draft; key?: string; restored: boolean}>('initial', {
      symbol: code, period: frame, market, limitUp, cached, last: initialBars.at(-1)?.close,
      stop: plan?.stop == null ? null : planPrice(plan.stop),
      details: plan?.details ?? newPlanDetails(frame, market === 'CN' ? 'regular' : mode, indicators),
      plan: plan && {side: plan.side, status: plan.status, size: plan.size, trigger: plan.trigger,
        revision: plan.revision, details: !!plan.details || null},
    });
    return {...initial, key: String(initial.key || requestId())};
  });
  const [draft, setDraft] = useState(initial.value),
    [dirty, setDirty] = useState(initial.restored),
    [busy, setBusy] = useState(false);
  const [error, setError] = useState(''),
    [notice, setNotice] = useState(initial.restored ? '已恢复本地草稿，尚未保存到 NAS。' : '');
  useEffect(()=>{onContextChange?.({symbol:draft.symbol,period:draft.period})},[draft.symbol,draft.period,onContextChange]);
  const storageKey = keyFor(draft.symbol,draft.period);
  const [beforeClear, setBeforeClear] = useState<Draft|null>(null);
  const [referencePeriod, setReferencePeriod] = useState<PlanPeriod>(initial.value.period),
    [refresh, setRefresh] = useState(0);
  const [editingStop, setEditingStop] = useState(false);
  const [filling, setFilling] = useState(false);
  const [fillStarted,setFillStarted] = useState(0), [elapsed,setElapsed] = useState(0);
  const [fillRevision,setFillRevision] = useState(0), [fillFailure,setFillFailure] = useState('');
  useEffect(()=>{
    if(!filling) return;
    const timer = window.setInterval(()=>setElapsed(Math.floor((Date.now()-fillStarted)/1000)),1000);
    return ()=>window.clearInterval(timer);
  },[filling,fillStarted]);
  const fillRequest = useRef<AbortController | null>(null);
  useLayoutEffect(()=>()=>{operations.cancel();fillRequest.current?.abort()},[operations]);
  const [agentText, setAgentText] = useState(''),
    [agentInput, setAgentInput] = useState('');
  const [data, setData] = useState<{
    key: string;
    bars: Partial<Record<PlanPeriod, Bar[]>>;
    issues: Partial<Record<PlanPeriod, string>>;
    loading: boolean;
  }>({ key: '', bars: {}, issues: {}, loading: true });
  const initialContext = useRef({ bars: initialBars, period, symbol, mode });
  const details = draft.details;
  const fields=useMemo(()=>planFields(market,details.strategy,details.structure_mode),
    [market,details.strategy,details.structure_mode]);
  const {strategy,board,indicatorEntry,autoStructure}=fields;
  const entryField = entryStrategies[strategy];
  const following = details.risk.defense_reference;
  const indicatorGroups = useRef({entry: details.entry, exit: details.exit});
  const patch = (values: Partial<Draft>) => {
    setBeforeClear(null);
    setDraft((previous) => ({ ...previous, ...values }));
    setDirty(true);
    setError('');
  };
  const patchDetails = (values: Partial<PlanDetails>) => patch({ details: { ...details, ...values } });
  const patchRisk = (values: Partial<PlanRisk>) => patchDetails({ risk: { ...details.risk, ...values } });
  const patchLevels = (values: Partial<PlanLevels>) => patchDetails({ levels: { ...emptyPlanLevels, ...details.levels, ...values } });
  const [watch,setWatch]=useState<TradeWatch>();
  let canonical = '';
  try {
    canonical = ledgerSymbol(draft.symbol, market);
  } catch {
    /* A partially typed symbol is not a request. */
  }
  type QuoteRequest = {period: PlanPeriod; mode: PlanDetails['mode']; reuse: boolean; url:string};
  const context = initialContext.current;
  const quotes = planDraftModel<{key:string;periods: string; requests: QuoteRequest[]}>('quotes', {
    details, period: draft.period, reference: referencePeriod, canonical, encoded:encodeURIComponent(canonical), refresh,
    context: {symbol: context.symbol, period: context.period, mode: context.mode, available: !!context.bars.length},
  });
  const dataKey=quotes.key;
  const quoteState=planDraftModel<{canFill:boolean;canSave:boolean;lastClose:number|null;hasBars:boolean}>('quote_state',{
    key:data.key,current:dataKey,symbol:canonical,loading:data.loading,auto:autoStructure,following:!!following,
    count:data.bars[draft.period]?.length,last:data.bars[draft.period]?.at(-1)?.close,issue:data.issues[draft.period],
  });
  // Keep the effect stable across text edits that do not change the requested bars.
  const requests = JSON.stringify(quotes.requests);

  useEffect(() => {
    if (!dirty) return;
    try {
      localStorage.setItem(
        storageKey,
        JSON.stringify(planDraftModel('cache',{revision:plan?.revision,id:initial.key,draft})),
      );
    } catch {
      setNotice('本地草稿暂时无法保存，请使用下方按钮保存到 NAS。');
    }
  }, [draft, dirty, storageKey, plan?.revision, initial.key]);
  useEffect(() => {
    onBusyChange?.(busy);
  }, [busy, onBusyChange]);
  useEffect(() => {
    if (!canonical) {
      setData({ key: dataKey, bars: {}, issues: {}, loading: false });
      return;
    }
    const controller = new AbortController();
    setData((previous) => ({ ...previous, key: previous.key, loading: true }));
    async function load() {
      const bars: Partial<Record<PlanPeriod, Bar[]>> = {},
        issues: Partial<Record<PlanPeriod, string>> = {};
      await Promise.all(
        (JSON.parse(requests) as QuoteRequest[]).map(async ({period: selected, mode: selectedMode, reuse, url}) => {
          if (reuse) {
            bars[selected] = initialContext.current.bars;
            return;
          }
          try {
            const response = await fetch(url,{signal:controller.signal});
            const result = await response.json();
            if (!response.ok) throw Error(result.detail || '行情读取失败');
            bars[selected] = sessionBars(result.bars as Bar[],selectedMode);
            if (result.stale) issues[selected] = '使用缓存行情';
          } catch (cause) {
            if (!controller.signal.aborted) issues[selected] = (cause as Error).message;
          }
        }),
      );
      if (!controller.signal.aborted) setData({ key: dataKey, bars, issues, loading: false });
    }
    void load();
    return () => controller.abort();
  }, [canonical, dataKey, requests, refresh]);
  const conditions=useMemo(()=>[...details.entry.items,...details.exit.items],[details.entry,details.exit]);
  const available=useMemo(()=>planAvailability(data.key,dataKey,Object.keys(data.bars),conditions.map(c=>c.period),board,!!following),
    [data.key,dataKey,data.bars,conditions,board,following]);
  const estimates = useMemo(() => {
    const output: Record<string, PlanEstimate> = {};
    for (const index of available.estimates) {
      const condition=conditions[index];
      const bars = data.bars[condition.period]!;
      try {
        output[condition.id] = estimatePlanCondition(bars, condition);
      } catch (cause) {
        output[condition.id] = {
          price: null,
          value: null,
          met: null,
          bar_time: bars.at(-1)?.time || 0,
          note: (cause as Error).message,
        };
      }
    }
    return output;
  }, [data.bars, conditions, available.estimates]);
  const references = useMemo(() => {
    if (!available.references) return [];
    try {
      return planReferencePrices(
        data.bars[referencePeriod] || [],
        referencePeriod,
        details.risk.entry_price,
        indicators,
      );
    } catch {
      return [];
    }
  }, [available.references, data.bars, referencePeriod, details.risk.entry_price, indicators]);
  const structure = useMemo(() => structureReferences(available.current ? data.bars[draft.period] || [] : [], draft.period),
    [data.bars, available.current, draft.period]);
  const candidateStructure = useMemo(() => referencePeriod === draft.period ? structure :
    structureReferences(available.current ? data.bars[referencePeriod] || [] : [], referencePeriod),
    [structure,referencePeriod,draft.period,data.bars,available.current]);
  const candidates=useMemo(()=>candidateGroups(draft.period,referencePeriod,autoStructure,candidateStructure,
    references,structureLabels,details.levels),
    [draft.period,referencePeriod,autoStructure,candidateStructure,references,details.levels]);
  const snapshotDetails = useMemo(() => planDraftModel<PlanDetails & {levels: PlanLevels}>('snapshot', {
    details, period: draft.period, canonical, reference: referencePeriod, structure, references,
    labels: structureLabels, defaults: emptyPlanLevels,
    prior: plan && {symbol: plan.symbol, period: plan.period, mode: plan.details?.mode},
  }), [details, draft.period, canonical, referencePeriod, structure, references, plan]);
  const levels = snapshotDetails.levels;
  const followedPrice = useMemo(() => {
    if (!following || !available.follow) return null;
    return followedDefense(data.bars[following.period] || [], following, details.risk.entry_price);
  }, [data.bars, available.follow, following, details.risk.entry_price]);
  const stop = following ? followedPrice : draft.stop == null ? null : planPrice(draft.stop);
  const rr = draft.side==='BUY'?rewardRisk({entry:details.risk.entry_price??0,stop:stop??0,target:levels.take_profit??0,qty:details.risk.qty,budget:details.risk.budget}):null;
  const [offer,showOffer]=useState(measured);
  const risk = planRiskValues(details.risk.entry_price, stop, details.risk.qty, details.risk.budget);
  function changeDefense(kind:'manual'|'fixed'|'reference',price:number|null,label?:string,track?:PlanRisk['defense_reference']){
    const edit=planDraftModel<{risk:PlanRisk;stop:number|null}>('defense',{
      kind,price,label,track,previous:draft.stop,risk:details.risk,
    });
    patch({stop:edit.stop,details:{...details,risk:edit.risk}});
  }
  const useDefense = (price: number, label: string, track?: PlanRisk['defense_reference']) =>
    changeDefense('reference',planPrice(price),label,track);
  function changeContext(next:Partial<Pick<Draft,'period'|'symbol'|'side'>>, nextMode=details.mode) {
    const edit = planDraftModel<{patch: Partial<Draft>; groups: typeof indicatorGroups.current}>('context', {
      draft, next, mode: nextMode, groups: indicatorGroups.current, defaults: emptyPlanLevels,
    });
    indicatorGroups.current = edit.groups;
    patch({...edit.patch, autofilled: undefined, fillContext: undefined});
    if (next.period) setReferencePeriod(next.period);
    setFillFailure('');setAgentText('');setAgentInput('');setNotice('');
  }
  function clearForm() {
    const cleared = planDraftModel<Pick<Draft,'details'|'stop'|'size'>>('clear', {
      blank: newPlanDetails(draft.period, details.mode), strategy: details.strategy,
    });
    patch({...cleared, autofilled: undefined, fillContext: undefined});
    indicatorGroups.current = {entry: cleared.details.entry, exit: cleared.details.exit};
    setBeforeClear(draft);setReferencePeriod(draft.period);setFillFailure('');setEditingStop(false);
    setAgentText('');setAgentInput('');setNotice('已清空当前表单，保存后才会更新 NAS。');
  }
  function changeStrategy(next: EntryStrategy) {
    const edit = planDraftModel<{patch: Partial<Draft>; groups: typeof indicatorGroups.current}>('strategy', {
      details, next, stop, groups: indicatorGroups.current,
    });
    indicatorGroups.current = edit.groups;
    patch(edit.patch);
  }

  async function save(event: FormEvent) {
    event.preventDefault();
    const request=operations.begin('save',quoteState,plan?.id,plan?.revision,loadedPlan?.revision);
    if (!request) return;
    if ('error' in request) {setError(request.error);return}
    setBusy(true);
    setError('');
    try {
      const prepared = planDraftModel<{error?: string; body: unknown}>('save', {
        draft, stop, canonical: ledgerSymbol(draft.symbol, market), snapshot: snapshotDetails,
        priorMode: plan?.details?.structure_mode, hasBars: quoteState.hasBars,
        names: details.entry.items.map(conditionLabel), id: initial.key, revision: plan?.revision,
      });
      if (prepared.error) throw Error(prepared.error);
      const result = await ledgerRequest<Plan>(
        market, request.path, request.method, prepared.body,
      );
      try {
        const stored = JSON.parse(localStorage.getItem(storageKey) || 'null');
        if (planDraftModel<boolean>('clear_cache',{stored,draft,revision:plan?.revision,id:initial.key})){
          localStorage.removeItem(storageKey);
        }
      } catch {
        /* The saved server record is authoritative. */
      }
      if (!operations.current(request.token)) return;
      setDirty(false);
      onSaved({ kind: 'plan', id: result.id, symbol: result.symbol });
    } catch (cause) {
      if (operations.current(request.token)) setError((cause as Error).message);
    } finally {
      if (operations.finish(request.token)) setBusy(false);
    }
  }
  async function fillForm() {
    const request=operations.begin('fill',quoteState);
    if (!request) return;
    if ('error' in request) {setError(request.error);return}
    const controller = new AbortController();
    fillRequest.current = controller;
    const id = requestId();
    const deadline = window.setTimeout(()=>controller.abort('timeout'),request.deadlineMs);
    const started = Date.now();
    setFillStarted(started);setElapsed(0);setFillFailure('');
    setFilling(true);setNotice('');setError('');
    try {
      const body=planDraftModel('fill_request',{id,canonical,draft,stop,snapshot:snapshotDetails,lastClose:quoteState.lastClose});
      const result = await ledgerRequest<{source:string;fields:FillFields;coverage:Coverage[]}>(
        market,request.path,request.method,body,controller.signal);
      if (!operations.current(request.token)) return;
      controller.signal.throwIfAborted();
      const edit = planDraftModel<{patch?: Partial<Draft>; notice: string}>('fill', {
        draft, result, canonical, keys: Object.keys(result.fields), defaults: emptyPlanLevels,
      });
      if (edit.patch) patch(edit.patch);
      setNotice(edit.notice);
    } catch (cause) {
      if (operations.current(request.token)) {
        const failure = planDraftModel<{delivery?: string; message: string}>('fill_failure', {
          id, timeout: controller.signal.reason === 'timeout', reason: (cause as Error).message,
        });
        if (failure.delivery !== undefined) recordDeliveryError(market, canonical, id, started, failure.delivery);
        setFillFailure(failure.message);
      }
    } finally {
      window.clearTimeout(deadline);
      if (operations.finish(request.token)) {
        fillRequest.current=null;
        setFilling(false);setFillRevision(n=>n+1);
      }
    }
  }

  async function copyForAgent() {
    const guidance = planDraftModel<string>('guidance', {market, symbol: draft.symbol, strategy, label: entryField.label});
    const text = guidance + '\n' + JSON.stringify({
      symbol: draft.symbol, period: draft.period, side: draft.side, size: draft.size, stop, details: snapshotDetails,
      ...(plan ? {id: plan.id, revision: plan.revision} : {}),
    }, null, 2);
    setAgentText(text);
    try {
      await navigator.clipboard.writeText(text);
      setNotice('已复制给 Agent 的任务和当前草稿。');
    } catch {
      setNotice('任务说明已生成，可在下方选中文字复制。');
    }
  }
  function importAgent() {
    try {
      const input = JSON.parse(
        agentInput
          .trim()
          .replace(/^```(?:json)?\s*/, '')
          .replace(/\s*```$/, ''),
      );
      const edit = planDraftModel<{patch: Partial<Draft> & {details: PlanDetails}; error?: string}>('import', {
        market, value: input, symbol: draft.symbol, details,
        defaults: newPlanDetails(draft.period, details.mode, indicators), sources: planSources, periods: periodNames,
      });
      if (edit.error) throw Error(edit.error);
      for (const group of [edit.patch.details.entry, edit.patch.details.exit]) {
        for (const item of group.items) item.id = requestId();
      }
      patch(edit.patch);
      setNotice('已填入 Agent 草稿，可以继续修改后保存。');
    } catch (cause) {
      setError((cause as Error).message);
    }
  }

  return (
    <>
    {watch&&<StockWatchDialog symbol={canonical} initialPeriod={draft.period} preset={watch} onClose={()=>setWatch(undefined)}/>}
    <form className="trade-plan-editor" onSubmit={save}>
      <fieldset disabled={busy || filling} className="plan-editor-fields">
        {offer&&draft.symbol===symbol&&draft.period===period&&<div className="plan-actions">
          <span>入场 {offer.entry} · 固定防守 {offer.stop} · 目标 {offer.target}。应用后将替换草稿中的对应价位及跟随防守。</span>
          <button type="button" onClick={()=>{
            patch({side:'BUY',stop:offer.stop,details:{...details,levels:{...emptyPlanLevels,...details.levels,take_profit:offer.target},
              risk:{...details.risk,entry_price:offer.entry,qty:offer.qty??details.risk.qty,budget:offer.budget??details.risk.budget,defense_source:'风险收益测量',defense_reference:null}}});
            showOffer(undefined);
          }}>应用测量值</button><button type="button" onClick={()=>showOffer(undefined)}>保留原值</button>
        </div>}
        <div className="plan-basics">
          <label className="plan-title-field">
            计划名称
            <input
              aria-label="交易计划名称"
              maxLength={100}
              value={details.title}
              placeholder="例如：日线共振后的回踩机会"
              onChange={(e) => patchDetails({ title: e.target.value })}
            />
          </label>
          <label>
            标的
            <input
              aria-label="计划标的"
              required
              readOnly={!!plan}
              value={draft.symbol}
              onChange={(e) => changeContext({symbol:e.target.value.toUpperCase()})}
            />
          </label>
          <label>
            计划周期
            <select
              aria-label="计划周期"
              value={draft.period}
              onChange={(e) => changeContext({period:e.target.value as PlanPeriod})}
            >
              {Object.entries(periodNames).map(([key, title]) => (
                <option key={key} value={key}>
                  {title}
                </option>
              ))}
            </select>
          </label>
          <label>
            方向
            <select
              aria-label="计划方向"
              disabled={!!plan}
              value={draft.side}
              onChange={(e) => changeContext({side:e.target.value as 'BUY' | 'SELL'})}
            >
              <option value="BUY">买入</option>
              <option value="SELL">卖出</option>
            </select>
          </label>
          <label>
            状态
            <select
              aria-label="计划状态"
              value={draft.status}
              onChange={(e) => patch({ status: e.target.value as Plan['status'] })}
            >
              {Object.entries(statusNames).map(([key, title]) => (
                <option key={key} value={key}>
                  {title}
                </option>
              ))}
            </select>
          </label>
          <label>后台跟踪
            <select aria-label="后台跟踪周期" value={details.tracking_period || ''}
              onChange={e=>patchDetails({tracking_period:(e.target.value || null) as PlanPeriod | null})}>
              <option value="">关闭</option>
              {Object.entries(periodNames).map(([key,title])=><option key={key} value={key}>{title}收盘</option>)}
            </select>
          </label>
          {fields.sessions && (
            <label>
              行情时段
              <select
                aria-label="计划行情时段"
                value={details.mode}
                onChange={(e) => changeContext({},e.target.value as PlanDetails['mode'])}
              >
                <option value="regular">常规</option>
                <option value="extended">盘前、常规、盘后</option>
                <option value="all">全时段</option>
              </select>
            </label>
          )}
        </div>
        {details.tracking_period && <p className="plan-help">状态为「进行中」时，在{periodNames[details.tracking_period]}收盘后记录。日汇总复用跟踪记录。跟随防守价沿用所选来源周期。</p>}
        <div className="plan-editor-columns">
          <div className="plan-main-fields">
            <section className="plan-entry-panel" aria-label="入场条件">
              <div className="plan-entry-heading">
                <h3>入场条件</h3>
                <button type="button" className="plan-fill-button" onClick={()=>void fillForm()}
                  disabled={!quoteState.canFill} title={!canonical ? '请先填写标的' : '只补空项，核对后保存'}>
                  <WandSparkles size={16} aria-hidden="true"/>{filling ? '正在填表…' : '一键填表'}
                </button>
              </div>
              <details className="plan-fill-context"><summary>填表依据 · {periodNames[draft.period]}</summary>
                <p>发送标的、主周期、方向、策略、入出场指标条件、关键价位、入场参考、防守价和止盈位。启用 AI 时附上主周期最多 80 根、最多两个更高周期各 40 根的开高低收、时间和成交量。</p>
                {draft.fillContext?.coverage?.length ? <ul>{draft.fillContext.coverage.map(f=><li key={f.period}>
                  {periodNames[f.period]} · {f.count} 根 · {f.mode==='all'?'全时段':f.mode==='extended'?'含盘前盘后':'常规时段'}
                  {f.last!==null && ' · '+displayTime(market,new Date(f.last*1000).toISOString())}
                  {f.stale && ' · 缓存未同步'} {f.issue}</li>)}</ul> : null}
              </details>
              {market==='CN' && <p className="plan-help">普通 A 股实行 T+1。今日新买股份最早下一交易日可卖，盘中退出应核对已有可卖数量。ETF 等品种按各自交易规则执行。</p>}
              {filling && <div className="plan-fill-progress">
                <span role="status">正在等待填表结果</span><span>{elapsed} 秒</span>
                <progress aria-label="等待填表结果"/>
              </div>}
              {fillFailure && <div className="plan-fill-error" role="alert">{fillFailure}</div>}
              <fieldset className="plan-entry-mode" aria-label="入场方式">
                {fields.strategies.map(key => {
                  const {label, icon: Icon} = entryStrategies[key];
                  return <label key={key}>
                    <input type="radio" name="entry-strategy" checked={strategy === key} onChange={()=>changeStrategy(key)}/>
                    <span><Icon aria-hidden="true" size={17}/>{label}</span>
                  </label>;
                })}
              </fieldset>
              <div className={board ? 'plan-board-notes' : 'plan-indicator-notes'}>
            {indicatorEntry && <PlanConditionsEditor
              label="入场理由"
              market={market} symbol={canonical}
              group={details.entry}
              period={draft.period}
              indicators={indicators}
              estimates={estimates}
              onChange={(entry) => patchDetails({ entry })}
              onPrice={(price) => patchRisk({ entry_price: price })}
            />}
            <label className="plan-note-field">
              {entryField.field}
              <textarea
                aria-label={entryField.field}
                maxLength={5000}
                rows={3}
                placeholder={entryField.placeholder}
                value={details.entry_note}
                onChange={(e) => patchDetails({ entry_note: e.target.value })}
              />
            </label>
            {!board && <PlanConditionsEditor
              label="出场条件"
              market={market} symbol={canonical}
              group={details.exit}
              period={draft.period}
              exit
              indicators={indicators}
              estimates={estimates}
              onChange={(exit) => patchDetails({ exit })}
              onPrice={useDefense}
            />}
            <label className="plan-note-field">
              {board ? '炸板、放弃与退出条件' : '出场补充'}
              <textarea
                aria-label={board ? '炸板、放弃与退出条件' : '出场条件补充'}
                maxLength={5000}
                rows={2}
                placeholder={board ? "记录放弃排板、炸板后及次日的处理条件。" : "例如：先减仓一半，剩余部分跟随均线。"}
                value={details.exit_note}
                onChange={(e) => patchDetails({ exit_note: e.target.value })}
              />
            </label>
              </div>
            {canonical && <FillHistory key={market+canonical} market={market} symbol={canonical} revision={fillRevision}/>}
            </section>
            <section className="plan-section">
              <div className="plan-section-heading"><h3>目标与缺口</h3></div>
              <div className="plan-risk-fields">
                {fields.levelFields.map(([key, label]) => {
                  return <label key={key}>{label}
                  <input aria-label={label} type="number" min={fields.positiveMin} step="any"
                    value={levels[key] ?? ''}
                    onChange={e => patchLevels({[key]: optionalNumber(e.target.value)})}/>
                </label>})}
              </div>
            </section>
            <section className="plan-section">
              <div className="plan-section-heading">
                <h3>风险与防守</h3>
                <small>{fields.currency}</small>
              </div>
              <div className="plan-risk-fields">
                <label>
                  入场参考价
                  <input
                    aria-label="入场参考价"
                    type="number"
                    min={fields.positiveMin}
                    step="any"
                    value={details.risk.entry_price ?? ''}
                    onChange={(e) => patchRisk({ entry_price: optionalNumber(e.target.value) })}
                  />
                </label>
                <label>
                  防守价
                  <input
                    aria-label="计划防守价"
                    type="number"
                    min={fields.positiveMin}
                    step="any"
                    value={stop == null ? '' : editingStop && !following ? stop : displayPlanPrice(stop)}
                    onBlur={()=>setEditingStop(false)}
                    readOnly={!!following}
                    onChange={(e) => {
                      setEditingStop(true);
                      changeDefense('manual',optionalNumber(e.target.value));
                    }}
                  />
                </label>
                <label>
                  计划股数
                  <input
                    aria-label="计划股数"
                    type="number"
                    min={fields.positiveMin}
                    step="any"
                    value={details.risk.qty ?? ''}
                    onChange={(e) => patchRisk({ qty: optionalNumber(e.target.value) })}
                  />
                </label>
                <label>
                  单笔风险预算
                  <input
                    aria-label="单笔风险预算"
                    type="number"
                    min={fields.positiveMin}
                    step="any"
                    value={details.risk.budget ?? ''}
                    onChange={(e) => patchRisk({ budget: optionalNumber(e.target.value) })}
                  />
                </label>
                <label>
                  仓位上限 %
                  <input
                    aria-label="计划仓位上限"
                    type="number"
                    min={fields.positionMin}
                    max={fields.positionMax}
                    step="any"
                    value={details.risk.max_position_percent ?? ''}
                    onChange={(e) => patchRisk({ max_position_percent: optionalNumber(e.target.value) })}
                  />
                </label>
                <label>
                  仓位安排
                  <input
                    aria-label="计划仓位安排"
                    maxLength={2000}
                    value={draft.size}
                    placeholder="例如：先买一半，回踩后再补"
                    onChange={(e) => patch({ size: e.target.value })}
                  />
                </label>
              </div>
              <p className="plan-help">防守位来源 · {details.risk.defense_source}{following && <> · 刷新行情时重算
                <button type="button" onClick={() => changeDefense('fixed',stop)}>改为固定价</button></>}</p>
              <div className={'plan-risk-summary' + (risk.overBudget ? ' over-budget' : '')}>
                <span>
                  每股价差 <b>{amount(risk.perShare)}</b>
                </span>
                <span>
                  价差比例 <b>{risk.percent === null ? '待定' : risk.percent.toFixed(2) + '%'}</b>
                </span>
                <span>
                  按计划股数估算亏损 <b>{amount(risk.loss)}</b>
                </span>
                {rr&&<span>收益风险比 <b>{rr.ratio.toFixed(2)} : 1</b>{Number.isFinite(rr.gain)&&<> · 潜在收益 {amount(rr.gain)}</>}</span>}
                {risk.overBudget && <strong>超过风险预算</strong>}
              </div>
              {stop !== null &&
                details.risk.entry_price !== null &&
                stop >= details.risk.entry_price && (
                  <p className="plan-help">当前防守价不低于入场参考价，请结合买卖方向核对风险安排。</p>
                )}
              <label className="plan-note-field">
                风险考虑
                <textarea
                  aria-label="计划风险考虑"
                  maxLength={5000}
                  rows={3}
                  placeholder="可以写跳空、财报、隔夜、流动性，以及触发防守后准备怎么处理。"
                  value={details.risk.note}
                  onChange={(e) => patchRisk({ note: e.target.value })}
                />
              </label>
            </section>
            <section className="plan-section" aria-label="计划监控">
              <div className="plan-section-heading"><h3>计划监控</h3><small>仅提醒，不下单</small></div>
              <p className="plan-help">优先按指标组判断，未设指标时使用参考价格。每项单独启动，防守价按当前值固定。</p>
              <div style={{display:'flex',gap:8,flexWrap:'wrap'}}>
              {([
                ['入场',details.entry,details.risk.entry_price,draft.side==='BUY'?'gte':'lte'],
                ['出场',details.exit,levels.take_profit,draft.side==='BUY'?'gte':'lte'],
                ['止损',null,stop,draft.side==='BUY'?'lte':'gte'],
                ['止盈',null,levels.take_profit,draft.side==='BUY'?'gte':'lte']
              ] as const).map(([label,group,price,op])=>{
                const conditions=group?.items.length?group:undefined;
                if(label==='止盈'&&!details.exit.items.length)return null;
                return <button type="button" key={label} disabled={!canonical||(!conditions&&!price)}
                  onClick={()=>setWatch({name:'计划 · '+label,conditions,price,op})}>
                  {label}监控 · {conditions?conditions.items.length+' 项条件':price?(op==='gte'?'≥ ':'≤ ')+price:'待填写'}</button>
              })}
              </div>
            </section>
            <label className="plan-note-field">
              其他想法
              <textarea
                aria-label="计划其他想法"
                maxLength={5000}
                rows={3}
                placeholder="保留自己的判断、待确认事项或 Agent 的分析。"
                value={details.notes}
                onChange={(e) => patchDetails({ notes: e.target.value })}
              />
            </label>
            <details className="plan-agent">
              <summary>手动导入 Agent 草稿</summary>
              <p className="plan-help">可把任务复制到 OpenClaw、Codex 或 DeepSeek，再将返回的 JSON 填入草稿。</p>
              <button type="button" onClick={() => void copyForAgent()}>
                <Copy size={14} />
                生成并复制任务
              </button>
              {agentText && <textarea aria-label="给Agent的任务" readOnly rows={5} value={agentText} />}
              <textarea
                aria-label="Agent计划草稿"
                rows={4}
                placeholder="粘贴 Agent 返回的 JSON"
                value={agentInput}
                onChange={(e) => setAgentInput(e.target.value)}
              />
              <button type="button" disabled={!agentInput.trim()} onClick={importAgent}>
                填入 Agent 草稿
              </button>
            </details>
          </div>
          <section className="plan-reference-panel" aria-label="点位候选">
            <div className="plan-section-heading">
              <h3>点位候选</h3>
              <button
                type="button"
                aria-label="刷新计划参考行情"
                disabled={data.loading || !canonical}
                onClick={() => setRefresh((value) => value + 1)}
              >
                <RefreshCw size={14} />
              </button>
            </div>
            <label>
              参考周期
              <select
                aria-label="价位参考周期"
                value={referencePeriod}
                onChange={(e) => setReferencePeriod(e.target.value as PlanPeriod)}
              >
                {Object.entries(periodNames).map(([key, title]) => (
                  <option key={key} value={key}>
                    {title}
                  </option>
                ))}
              </select>
            </label>
            <label className="plan-structure-mode"><input type="checkbox" checked={autoStructure}
              onChange={e=>patchDetails({structure_mode:e.target.checked?'auto':'manual',levels})}/>
              保存计划周期的自动结构价位</label>
            {data.loading && (
              <p role="status" className="plan-help">
                正在读取参考行情…
              </p>
            )}
            {Object.entries(data.issues).map(([key, message]) => (
              <p key={key} className="plan-data-issue">
                {periodNames[key as PlanPeriod]} · {message}
              </p>
            ))}
            {candidates.map(group=>
              <details key={group.name} className="plan-candidate-group" open={group.open || undefined}>
                <summary>{group.name}<small>{group.rows.length}</small></summary>
                {group.rows.map(({row,source})=><div className="plan-reference-row" key={row.label}>
                  <div><span>{row.label}</span><strong>{displayPlanPrice(row.price)}</strong></div>
                  <button type="button" onClick={()=>useDefense(row.price,periodNames[row.period]+' · '+row.label)}>设为防守</button>
                  <button type="button" onClick={()=>patchLevels({take_profit:row.price})}>设为止盈</button>
                  {source && <button type="button" onClick={()=>{
                    useDefense(row.price,periodNames[row.period]+' · '+row.label,
                      {period:row.period,label:row.label,condition:source.condition});
                  }}>跟随防守</button>}
                </div>)}
              </details>)}
            <PlanFibonacci symbol={canonical} period={referencePeriod} mode={details.mode} refresh={refresh}
              actions={{onDefense:(price,label)=>useDefense(planPrice(price),label),
                onTarget:price=>patchLevels({take_profit:planPrice(price)})}}/>
            {references[0] && (
              <p className="plan-help">
                行情 K 线时间
                <br />
                {displayTime(market, new Date(references[0].bar_time * 1000).toISOString())}
              </p>
            )}
          </section>
        </div>
      </fieldset>
      {notice && (
        <p role="status" className="plan-notice">
          <Check size={14} />
          {notice}
        </p>
      )}
      {error && (
        <p role="alert" className="plan-error">
          {error}
        </p>
      )}
      <div className="plan-save-bar">
        <span>{dirty ? '本地草稿 · 保存后同步到 NAS' : '可先保存草稿，之后继续完善'}</span>
        {beforeClear ? <button type="button" disabled={busy || filling} onClick={()=>{patch(beforeClear);indicatorGroups.current={entry:beforeClear.details.entry,exit:beforeClear.details.exit};setNotice('已恢复清空前的草稿。')}}>撤销清空</button> :
          <button type="button" disabled={busy || filling} onClick={clearForm}>一键清空</button>}
        <button type="button" disabled={busy} onClick={onCancel}>
          关闭
        </button>
        <button type="submit" className="plan-primary" disabled={busy || filling || !quoteState.canSave}>
          <Save size={15} />
          {busy ? '保存中…' : '保存计划'}
        </button>
      </div>
    </form></>
  );
}
