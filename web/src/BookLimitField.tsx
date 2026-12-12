import {useDepthBook} from './useDepthBook';
import type {LimitSelection, LimitSource, TradingBook} from './bookLimit';

export function useTradingBook(symbol: string, enabled: boolean) {
  return useDepthBook<TradingBook>(symbol,enabled,true);
}

export function BookLimitField({selection, onChange, message, readAt, disabled}: {
  selection: LimitSelection; onChange: (value: LimitSelection) => void;
  message: string; readAt?: number; disabled: boolean;
}) {
  const {source, rank} = selection;
  return <>
    <label>限价来源<select aria-label="限价来源" value={source} disabled={disabled}
      onChange={e => onChange({...selection, source: e.target.value as LimitSource})}>
      <option value="manual">手动输入</option><option value="mid">中间价（买一与卖一均价）</option>
      <option value="buy">买盘价</option><option value="sell">卖盘价</option>
    </select>
      {source !== 'manual' && <small className="stock-book-status">{message || ('更新 ' +
      new Date((readAt || 0) * 1000).toLocaleTimeString('zh-CN', {hour12: false}) + ' · 预览锁价')}</small>}
    </label>
    {(source === 'buy' || source === 'sell') && <label>盘口档位<select aria-label="盘口档位" value={rank} disabled={disabled}
      onChange={e => onChange({...selection, rank: Number(e.target.value)})}>
      {Array.from({length: 60}, (_, i) => <option key={i} value={i + 1}>{source === 'buy' ? '买' : '卖'} {i + 1} 价</option>)}
    </select></label>}

  </>;
}
