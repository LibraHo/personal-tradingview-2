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
  ['emotion','市场情绪'],['rank','板块行情'],['liquidity','成交额与排名'],['flow','主力净流入'],['board','打板行情'],['market','全球指数']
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

type Benchmark=RadarItem&{price?:number;change_percent?:number;update_time?:string;timestamp?:number;provider?:string};
type Quotes={quotes:Benchmark[];stale?:boolean};
const labels:Record<string,string>={HSI:'恒生指数',HSCEI:'恒生国企指数',N225:'日经 225',KS11:'韩国 KOSPI',SENSEX:'印度 SENSEX',FTSE:'英国富时 100',GDAXI:'德国 DAX',FCHI:'法国 CAC 40',DJIA:'道琼斯工业指数',SPX:'标普 500',NDX:'纳斯达克 100'};
let recentWorld:Quotes|undefined;
function Benchmarks({market,onOpen}:Pick<Props,'market'|'onOpen'>){
  const [world,setWorld]=useState(recentWorld);
  const [local,setLocal]=useState<Quotes>();
  const [error,setError]=useState('');
  useEffect(()=>{
    const controller=new AbortController();
    async function load(global:boolean){
      try{
        const path=global?'/api/radar/heatmap?market=CN&kind=liquidity&page=world':'/api/quotes?symbols=SH.000001%2CSZ.399001%2CSZ.399006%2CSH.000300';
        const r=await fetch(path,{signal:controller.signal,cache:'no-store'});
        const v=await r.json();
        if(!r.ok||!v.quotes?.length)throw Error();
        if(global){recentWorld=v;setWorld(v)}else setLocal(v);
      }catch{if(!controller.signal.aborted)setError(prev=>prev+(global?'海外指数未更新，请检查东方财富数据源。':'A 股指数未更新。'))}
    }
    void load(false);void load(true);
    return ()=>controller.abort();
  },[]);
  function quote(q:Benchmark){
    return <><strong>{labels[q.symbol]||q.name||q.symbol}</strong><span>{q.price?.toFixed(2)??'—'}　<b className={q.change_percent?(q.change_percent>0?'radar-up':'radar-down'):''}>{q.change_percent==null?'—':q.change_percent+'%'}</b></span>
      <small>{q.provider} · {q.timestamp?new Date(q.timestamp*1000).toLocaleString('zh-CN',{timeZone:'Asia/Shanghai'}):q.update_time||'时间未知'}</small></>;
  }
  return <section><h3>全球市场 · 指数行情</h3>
    <p className="radar-meta">A 股使用当前报价源，海外指数使用东方财富。均显示北京时间，各市场收盘时间和行情延迟不同。</p>
    {error&&<p role="status">{error}</p>}
    {(!world||!local)&&!error&&<p role="status">正在读取指数行情…</p>}
    {(world?.stale||local?.stale)&&<p role="status">当前为缓存报价，请核对时间。</p>}
    <div className="radar-benchmarks">{local?.quotes.map(q=><button key={q.symbol} onClick={()=>onOpen(q)}>{quote(q)}</button>)}
      {world?.quotes.map(q=><article key={q.symbol}>{quote(q)}</article>)}</div>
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
