import {useEffect, useState} from 'react';
import type {LimitSelection, LimitSource, TradingBook} from './bookLimit';

export function useTradingBook(symbol: string, enabled: boolean) {
  const [data, setData] = useState<{book: TradingBook | null; error: string}>({book: null, error: ''});
  const [visible, setVisible] = useState(!document.hidden);
  useEffect(() => {
    const change = () => setVisible(!document.hidden);
    document.addEventListener('visibilitychange', change);
    return () => document.removeEventListener('visibilitychange', change);
  }, []);
  useEffect(() => {
    setData({book: null, error: ''});
    if (!enabled || !visible) return;
    if (!/^US\.[A-Z][A-Z0-9.]{0,11}$/.test(symbol)) {
      setData({book: null, error: '请输入完整的 US.股票代码'});
      return;
    }
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    let controller: AbortController;
    const read = async () => {
      controller = new AbortController();
      const timeout = setTimeout(() => controller.abort(), 5000);
      try {
        const response = await fetch(new URL('/api/market/depth?symbol=' + encodeURIComponent(symbol), location.origin), {
          credentials: 'same-origin', cache: 'no-store', signal: controller.signal,
        });
        const book = await response.json();
        if (!response.ok) throw Error(book.detail || '盘口读取失败');
        if (book.symbol !== symbol || !Array.isArray(book.levels)) throw Error('盘口数据不完整');
        if (!stopped) setData({book, error: ''});
      } catch (error) {
        if (!stopped) setData({book: null, error: controller.signal.aborted ? '盘口读取超时' : String(error instanceof Error ? error.message : error)});
      } finally {
        clearTimeout(timeout);
        if (!stopped) timer = setTimeout(read, 2000);
      }
    };
    void read();
    return () => { stopped = true; clearTimeout(timer); controller.abort(); };
  }, [enabled, symbol, visible]);
  return visible && enabled ? data : {book: null, error: ''};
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
