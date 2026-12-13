import {useEffect, useState} from 'react';
import {zoneKind,textNote} from './drawingNames';
import {drawingsForPeriod, normalizeDrawingRecords, type TrendDrawing} from './drawingTools';
import {planDraftModel} from './planDraftModel';
import type {PlanCondition} from './tradePlanAnalysis';
import type {ReviewMarket} from './reviewClient';

export default function PlanTrendPicker({market, symbol, condition, name, onChange}: {
  market:ReviewMarket; symbol:string; condition:PlanCondition; name:string;
  onChange:(params:PlanCondition['params'])=>void;
}) {
  const [records, setRecords] = useState<Record<string,TrendDrawing[]>>({});
  const [status, setStatus] = useState('');
  const [refresh, setRefresh] = useState(0);
  useEffect(() => {
    const controller = new AbortController();
    setStatus('正在读取图上趋势线…');
    fetch('/api/settings/workspace?drawings_only=true',{signal:controller.signal, cache:'no-store'})
      .then(async response => {
        if (!response.ok) throw Error();
        const result = await response.json();
        if (!controller.signal.aborted) {
          setRecords(normalizeDrawingRecords(result.value?.markets?.[market]?.trends, 'trend'));
          setStatus('');
        }
      })
      .catch(() => { if (!controller.signal.aborted) setStatus('读取图上趋势线失败'); });
    return () => controller.abort();
  }, [market, refresh]);
  const {options:choices,selected,hint,zone}=planDraftModel<{
    options:[string,PlanCondition['params']][];selected:string;hint:string;zone:string;
  }>('trend_choices',{
    market,params:condition.params,lines:drawingsForPeriod(records,symbol,condition.period).filter(line=>!zoneKind(line.id)&&!textNote(line.id)).map(line=>line.points),
  });
  const options=new Map(choices);
  const formatTime = (t:unknown) => new Date(Number(t)*1000).toLocaleString('zh-CN',{
    timeZone:zone,year:'numeric',month:'2-digit',day:'2-digit',
    hour:'2-digit',minute:'2-digit',hour12:false,
  });
  return <div className="plan-trend-picker">
    <label>图上趋势线
      <select aria-label={name+'趋势线'} required value={selected}
        onChange={event=>onChange(options.get(event.target.value) ?? {})}>
        <option value="">请选择趋势线</option>
        {Array.from(options,([id,p])=><option key={id} value={id}>
          {formatTime(p.time1)} · {String(p.price1)} → {formatTime(p.time2)} · {String(p.price2)}
        </option>)}
      </select>
    </label>
    <small>{status || hint}</small>{' '}
    <button type="button" onClick={()=>setRefresh(v=>v+1)}>刷新趋势线</button>
  </div>;
}
