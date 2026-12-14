import {useEffect,useState} from 'react';
import {Radar,RefreshCw} from 'lucide-react';
import './market-radar.css';
import './daily-review.css';
import IndustryLiquidity from './IndustryLiquidity';
import LimitBoard from './LimitBoard';
import MarketMembers from './MarketMembers';
import MarketRankings from './MarketRankings';
import {rankingsModel} from './rankingsHost';
import MarketEmotion from './MarketEmotion';
import MarketAnalytics from './MarketAnalytics';

export type RadarItem={symbol:string;name:string;instrument?:string;change?:number|null;turnover?:number|null;up?:number|null;down?:number|null;flat?:number|null;leader?:string};
type Props={
  market:'US'|'CN';
  favorites:string[];
  onFavorite:(item:RadarItem)=>void;
  onOpen:(item:RadarItem)=>void;
  onScan:(name:string,items:RadarItem[])=>void;
};
const columns=[
  ['emotion','市场情绪'],['rank','板块行情'],['liquidity','成交额与排名'],['flow','主力净流入'],['board','打板行情'],['market','大盘行情']
] as const;
type Tab=typeof columns[number][0];

function BoardSection({onOpen}:Pick<Props,'onOpen'>){
  const [available,setAvailable]=useState<boolean|null>(null);
  const [summary,setSummary]=useState('正在读取涨跌停统计…');
  useEffect(()=>{
    if(available!==false)return;
    const controller=new AbortController();
    fetch('/api/radar/emotion?market=CN',{signal:controller.signal,cache:'no-store'})
      .then(res=>{if(!res.ok)throw Error();return res.json()})
      .then(v=>setSummary('涨停 '+(v.limit_up??'—')+' 家 · 跌停 '+(v.limit_down??'—')+' 家'+(v.data_time?' · '+v.data_time:'')))
      .catch(()=>{if(!controller.signal.aborted)setSummary('暂时无法读取涨跌停统计')});
    return ()=>controller.abort();
  },[available]);
  if(available===false)return <section className="limit-board" role="status">
    <strong>{summary}</strong>
    <p>当前行情源未启用涨跌停池，封板明细、炸板、晋级和昨日反馈暂不可用。</p>
  </section>;
  return <>
    <LimitBoard refresh={0} onOpen={onOpen} onAvailability={setAvailable}/>
    {available&&<MarketAnalytics market="CN" onOpen={onOpen}/>}

  </>;
}

type Benchmark=RadarItem&{price?:number;change_percent?:number;update_time?:string;provider?:string};
function Benchmarks({market,onOpen}:Pick<Props,'market'|'onOpen'>){
  const [data,setData]=useState<{quotes:Benchmark[];stale?:boolean}>();
  const [error,setError]=useState(false);
  useEffect(()=>{
    const controller=new AbortController();
    const symbols=market==='CN'?'SH.000001,SZ.399001,SZ.399006,SH.000300':'US.SPY,US.QQQ,US.DIA,US.IWM';
    fetch('/api/quotes?symbols='+encodeURIComponent(symbols),{signal:controller.signal,cache:'no-store'})
      .then(r=>r.json()).then(v=>{if(!v.quotes?.length)throw Error();setData(v)})
      .catch(()=>{if(!controller.signal.aborted)setError(true)});
    return ()=>controller.abort();
  },[market]);
  return <section><h3>{market==='CN'?'主要指数':'主要指数 ETF'}</h3>
    {!data&&<p role="status">{error?'无法读取大盘报价，请刷新重试。':'正在读取大盘报价…'}</p>}
    {data?.stale&&<p role="status">当前为缓存报价，请核对时间。</p>}
    <div className="radar-benchmarks">{data?.quotes.map(q=><button key={q.symbol} onClick={()=>onOpen(q)}>
      <strong>{q.name||q.symbol}</strong><span>{q.price?.toFixed(2)??'—'}　<b className={q.change_percent?(q.change_percent>0?'radar-up':'radar-down'):''}>{q.change_percent==null?'—':q.change_percent+'%'}</b></span>
      <small>{q.provider} · {q.update_time||'时间未知'}</small></button>)}</div>
    {market==='US'&&<MarketAnalytics market={market} onOpen={onOpen}/>}
  </section>;
}

export default function MarketRadar({market,favorites,onFavorite,onOpen,onScan}:Props){
  const [tab,setTab]=useState<Tab>(()=>{
    const query=new URLSearchParams(location.search);
    const requested=query.get('view')==='emotion'?'emotion':query.get('tab');
    return columns.find(([key])=>key===requested&&(!['board','flow'].includes(key)||market==='CN'))?.[0]??'emotion';
  });
  const [board,setBoard]=useState<RadarItem|null>(null);
  const [model]=useState(rankingsModel);
  const [busy,setBusy]=useState(false);
  const [refresh,setRefresh]=useState(0);
  const [memberOf,setMemberOf]=useState<RadarItem|null>(null);
  const closeMembers=()=>setMemberOf(null);
  function select(next:Tab,item:RadarItem|null=null){
    closeMembers();
    setBoard(item);
    setTab(next);
  }
  return <section className="daily-review market-radar" aria-label="市场雷达">
    <div className="review-page-header">
      <div className="review-page-title"><span className="review-title-icon"><Radar size={23}/></span>
        <div><h1>市场雷达</h1><p>{market==='CN'?'沪深 A 股 · 板块轮动、打板行情与市场广度':'美股 · 行业轮动与市场广度'}</p></div>
      </div>
      <button disabled={tab==='rank'&&busy} onClick={()=>setRefresh(n=>n+1)}><RefreshCw size={15}/>刷新</button>
    </div>
    <nav className="review-tabs" aria-label="市场雷达栏目">
      {columns.map(([key,label])=>(key==='board'||key==='flow')&&market!=='CN'?null:
        <button key={key} aria-pressed={tab===key} onClick={()=>select(key)}>{label}</button>)}
    </nav>
    {tab==='rank'&&<>
      <MarketRankings model={model} market={market} refresh={refresh} favorites={favorites} onBusy={setBusy} onKind={closeMembers}
        onOpen={onOpen} onFavorite={onFavorite} onScan={onScan} onMembers={setMemberOf}/>
      {memberOf&&<MarketMembers board={memberOf} onClose={closeMembers} onEmotion={item=>select('emotion',item)}
        onOpen={onOpen} onFavorite={onFavorite} onScan={onScan}/>}
    </>}
    {(tab==='liquidity'||tab==='flow')&&<IndustryLiquidity key={market+tab} market={market} refresh={refresh} flow={tab==='flow'}/>}
    {tab==='market'&&<Benchmarks key={refresh} market={market} onOpen={onOpen}/>}
    {tab==='board'&&market==='CN'&&<BoardSection key={refresh} onOpen={onOpen}/>}
    {tab==='emotion'&&<>
      <MarketEmotion market={market} board={board} refresh={refresh} clear={()=>setBoard(null)}/>

    </>}
  </section>;
}
