import {useEffect, useRef, useState} from 'react';
import {CandlestickSeries, ColorType, createChart, type CandlestickData, type UTCTimestamp} from 'lightweight-charts';
import {readFillDay,type FillChartTarget} from './fillChartHistory';
import {marketToday,type ReviewMarket} from './reviewClient';
import {zone,type Fill} from './tradeBookClient';

function DayCandles({symbol, day, contract, market, period}:{symbol:string; day:string; contract:boolean; market:ReviewMarket; period:'5m'|'1d'}) {
  const host = useRef<HTMLDivElement>(null);
  const [bars, setBars] = useState<CandlestickData<UTCTimestamp>[]>([]);
  const [notice, setNotice] = useState('正在读取成交日行情…');
  useEffect(() => {
    const controller = new AbortController();
    async function load() {
      const rows=await readFillDay(symbol,day,period,market==='US'&&!contract&&period==='5m'?'all':'regular',controller.signal);
      if (controller.signal.aborted) return;
      if (!rows.length) {setNotice('行情源未返回该证券在成交日的 K 线'); return}
      setBars(rows.map(row=>({...row,time:row.time as UTCTimestamp})));
      setNotice('');
    }
    void load().catch(error => {if (!controller.signal.aborted) setNotice('无法读取成交日行情 · ' + error.message)});
    return () => controller.abort();
  }, [symbol, day, contract, market, period]);
  useEffect(() => {
    if (!host.current || !bars.length) return;
    const formatter = new Intl.DateTimeFormat('zh-CN', {
      timeZone:zone(market), ...(period==='1d' ? {month:'2-digit',day:'2-digit'} : {hour:'2-digit',minute:'2-digit',hourCycle:'h23'}),
    });
    const formatTime = (time:number) => formatter.format(time * 1000);
    const chart = createChart(host.current, {
      autoSize:true, layout:{background:{type:ColorType.Solid,color:'transparent'},textColor:getComputedStyle(host.current).color},
      localization:{timeFormatter:formatTime},
      timeScale:{timeVisible:true,secondsVisible:false,tickMarkFormatter:formatTime},
    });
    chart.addSeries(CandlestickSeries).setData(bars);
    chart.timeScale().fitContent();
    return () => chart.remove();
  }, [bars, market, period]);
  return <><div ref={host} className="book-day-chart" hidden={Boolean(notice)} aria-label={symbol+' 成交日 K 线'}/>
    {notice && <p role="status" className="review-muted">{notice}</p>}</>;
}

export default function FillDayChart({fill,market,onOpen}:{fill:Fill;market:ReviewMarket;onOpen:(target:FillChartTarget)=>void}) {
  const [contract, setContract] = useState(false);
  const [period,setPeriod] = useState<'5m'|'1d'>('5m');
  const day = marketToday(market, new Date(fill.at));
  const symbol = contract ? fill.code : fill.symbol;
  return <section><h3>成交日行情</h3>
    {fill.kind==='option' && <div className="book-links">
      <button type="button" aria-pressed={!contract} onClick={()=>setContract(false)}>标的股票</button>
      <button type="button" aria-pressed={contract} onClick={()=>setContract(true)}>期权合约</button>
    </div>}
    {market==='CN'&&<div className="book-links"><label>行情周期 <select value={period} onChange={e=>setPeriod(e.target.value==='1d'?'1d':'5m')}>
      <option value="5m">5 分钟</option><option value="1d">日线</option></select></label></div>}
    <small><button type="button" className="book-day-symbol" aria-label={`打开 ${symbol} 成交日图表`} onClick={()=>onOpen({symbol,day,period,contract})}>{symbol}</button> · {day} {market==='US'?'美东':'北京'}时间 · {period==='5m'?'5 分钟':'日线'} · 不复权</small>
    <DayCandles key={market+symbol+day+period} symbol={symbol} day={day} contract={contract} period={period} market={market}/>
  </section>;
}
