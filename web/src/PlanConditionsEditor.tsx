import {planDraftModel} from './planDraftModel';
import { Plus, Trash2 } from 'lucide-react';
import type { Indicator } from './indicators';
import { periodNames, type PlanPeriod } from './tradeBookClient';
import AdvancedParameters from './AdvancedParameters';
import PlanTrendPicker from './PlanTrendPicker';
import type {ReviewMarket} from './reviewClient';
import {
  conditionLabel,
  newPlanCondition,
  planSources,
  type PlanCondition,
  type PlanConditions,
  type PlanEstimate,
  type PlanSource,
} from './tradePlanAnalysis';

type Controls={
  add:string;priceAction:string;full:boolean;
  rows:{
    name:string;signals:[string,string][];parameters:'none'|'periods'|'reset'|'pulse'|'numbers';
    threshold:null|{min:number;max?:number};band:boolean;trend:boolean;
    fields:{key:string;label:string;min:number;max:number;step:string}[];
    status:string;hint:boolean;note:string;
  }[];
};

type Props = {
  market: ReviewMarket;
  symbol: string;
  label: string;
  group: PlanConditions;
  period: PlanPeriod;
  exit?: boolean;
  indicators: Indicator[];
  estimates: Record<string, PlanEstimate>;
  onChange: (group: PlanConditions) => void;
  onPrice: (price: number, label: string) => void;
};

export default function PlanConditionsEditor({
  market, symbol,
  label,
  group,
  period,
  exit = false,
  indicators,
  estimates,
  onChange,
  onPrice,
}: Props) {
  const controls=planDraftModel<Controls>('condition_controls',{
    group,exit,label,estimates,keys:group.items.map(c=>Object.keys(c.params)),
  });
  const change=(event:object)=>onChange(planDraftModel<PlanConditions>('condition_change',{group,...event}));
  const patch=(id:string,patch:Partial<PlanCondition>)=>change({id,patch});
  return (
    <section className="plan-section">
      <div className="plan-section-heading">
        <h3>{label}</h3>
        <select
          aria-label={label + '组合方式'}
          value={group.join}
          onChange={e=>change({join:e.target.value})}
        >
          <option value="all">全部满足</option>
          <option value="any">任一满足</option>
        </select>
      </div>
      {group.items.map((condition, index) => {
        const estimate = estimates[condition.id];
        const row=controls.rows[index];
        const {name}=row;
        const locked=condition.source==='CHANLUN'&&condition.signal.endsWith('_LOCKED');
        return (
          <div className="plan-condition-row" key={condition.id}>
            <div className="plan-condition-fields">
              <label>
                指标
                <select
                  aria-label={name + '指标'}
                  value={condition.source}
                  onChange={(e) =>
                    patch(condition.id,newPlanCondition(e.target.value as PlanSource,condition.period,exit,indicators))
                  }
                >
                  {Object.entries(planSources).map(([key, title]) => (
                    <option key={key} value={key}>
                      {title}
                    </option>
                  ))}
                </select>
              </label>
              <label>
                周期
                <select
                  aria-label={name + '周期'}
                  value={condition.period}
                  onChange={(e)=>patch(condition.id,{period:e.target.value as PlanPeriod})}
                >
                  {Object.entries(periodNames).map(([key, title]) => (
                    <option key={key} value={key}>
                      {title}
                    </option>
                  ))}
                </select>
              </label>
              <label>
                条件
                <select
                  aria-label={name + '判断'}
                  value={condition.signal}
                  onChange={(e) => patch(condition.id, {
                    signal: e.target.value as PlanCondition['signal'],
                    confirmation: e.target.value.endsWith('_LOCKED') ? 'close' : condition.confirmation,
                  })}
                >
                  {row.signals.map(([value,title])=><option key={value} value={value}>{title}</option>)}
                </select>
              </label>
              <button
                type="button"
                className="plan-remove"
                aria-label={'删除' + name}
                onClick={() =>
                  change({id:condition.id,remove:true})
                }
              >
                <Trash2 size={15} />
              </button>
              {row.parameters === 'pulse' && (
                <label>
                  数量
                  <select
                    aria-label={name + '红绿数量'}
                    value={condition.threshold}
                    onChange={(e) => patch(condition.id, { threshold: Number(e.target.value) })}
                  >
                    {[1, 2, 3, 4, 5, 6].map((value) => (
                      <option key={value} value={value}>
                        {value}
                      </option>
                    ))}
                  </select>
                </label>
              )}
              {row.threshold && (
                <label>
                  阈值
                  <input
                    aria-label={name + '阈值'}
                    type="number"
                    required
                    min={row.threshold.min} max={row.threshold.max}
                    step="any"
                    value={condition.threshold || ''}
                    onChange={(e) => patch(condition.id, { threshold: Number(e.target.value) })}
                  />
                </label>
              )}
              {row.band && (
                <label>
                  轨道
                  <select
                    aria-label={name + '布林轨道'}
                    value={condition.line}
                    onChange={(e) => patch(condition.id, { line: e.target.value as PlanCondition['line'] })}
                  >
                    <option value="upper">上轨</option>
                    <option value="mid">中轨</option>
                    <option value="lower">下轨</option>
                  </select>
                </label>
              )}
              <label className="plan-confirmation">
                确认
                <select
                  aria-label={name + '确认方式'}
                  disabled={locked}
                  value={locked?'close':condition.confirmation}
                  onChange={(e) => patch(condition.id, { confirmation: e.target.value as 'close' | 'live' })}
                >
                  <option value="close">收线确认</option>
                  <option value="live">盘中观察</option>
                </select>
              </label>
            </div>
            {row.trend && <PlanTrendPicker market={market} symbol={symbol} condition={condition}
              name={name} onChange={params=>patch(condition.id,{params})}/>}
            <div className="plan-condition-result">
              <span>{row.status}</span>
              {estimate?.price != null && (
                <button type="button" onClick={() => onPrice(estimate.price!, conditionLabel(condition))}>
                  {controls.priceAction} {estimate.price.toFixed(2)}
                </button>
              )}
              {row.hint &&
                <small>使用最新 K 线试算，收线后确认。</small>}
              {row.note && <small>{row.note}</small>}
            </div>
            {row.parameters !== 'none' && (
              <details className="plan-condition-parameters">
                <summary>计算参数</summary>
                {row.parameters === 'pulse' ? (
                  <AdvancedParameters
                    name="SIXPULSE"
                    params={JSON.stringify(condition.params)}
                    onChange={(value) => patch(condition.id, { params: JSON.parse(value) })}
                  />
                ) : row.parameters === 'periods' ? (
                  <label>
                    BBI 周期
                    <input
                      aria-label={name + 'BBI周期'}
                      defaultValue={(condition.params.periods as number[]).join(',')}
                      onBlur={(e) => {
                        const periods = e.target.value
                          .split(/[,，\s]+/)
                          .filter(Boolean)
                          .map(Number);
                        const params=planDraftModel<{periods:number[]}|null>('condition_periods',{values:periods});
                        if(params)patch(condition.id,{params});
                        else e.target.value = (condition.params.periods as number[]).join(',');
                      }}
                    />
                  </label>
                ) : row.parameters === 'reset' ? (
                  <label>
                    重置
                    <select
                      value={String(condition.params.reset)}
                      onChange={(e) => patch(condition.id, { params: { reset: e.target.value } })}
                    >
                      <option value="session">每个交易时段</option>
                      <option value="day">每个交易日</option>
                      <option value="never">已加载历史</option>
                    </select>
                  </label>
                ) : (
                  <div className="plan-parameter-fields">
                    {row.fields.map(({key,label,min,max,step}) => (
                      <label key={key}>
                        {label}
                        <input
                          aria-label={name + '参数' + key}
                          type="number"
                          required
                          min={min} max={max} step={step}
                          value={Number(condition.params[key]) || ''}
                          onChange={(e) =>
                            patch(condition.id, {
                              params: { ...condition.params, [key]: Number(e.target.value) },
                            })
                          }
                        />
                      </label>
                    ))}
                  </div>
                )}
              </details>
            )}
          </div>
        );
      })}
      <button
        type="button"
        className="plan-add"
        disabled={controls.full}
        onClick={()=>change({add:newPlanCondition('SIXPULSE',period,exit,indicators)})}
      >
        <Plus size={14} />
        {controls.add}
      </button>
    </section>
  );
}
