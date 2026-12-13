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
  ['rank','板块排行'],['board','打板行情'],['emotion','市场情绪']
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

export default function MarketRadar({market,favorites,onFavorite,onOpen,onScan}:Props){
  const [tab,setTab]=useState<Tab>(()=>{
    const query=new URLSearchParams(location.search);
    const requested=query.get('view')==='emotion'?'emotion':query.get('tab');
    return columns.find(([key])=>key===requested&&(key!=='board'||market==='CN'))?.[0]??'rank';
  });
  const [mode,setMode]=useState<'live'|'history'|'flow'>(()=>{
    const q=new URLSearchParams(location.search).get('tab');
    return q==='liquidity'?'history':q==='flow'&&market==='CN'?'flow':'live';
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
      <button disabled={tab==='rank'&&mode==='live'&&busy} onClick={()=>setRefresh(n=>n+1)}><RefreshCw size={15}/>刷新</button>
    </div>
    <nav className="review-tabs" aria-label="市场雷达栏目">
      {columns.map(([key,label])=>key==='board'&&market!=='CN'?null:
        <button key={key} aria-pressed={tab===key} onClick={()=>select(key)}>{label}</button>)}
    </nav>
    {tab==='rank'&&<>
      <div className="rank-modes" role="group" aria-label="板块排行视图">
        <button aria-pressed={mode==='live'} onClick={()=>setMode('live')}>最新行情</button>
        <button aria-pressed={mode==='history'} onClick={()=>setMode('history')}>成交额与历史排名</button>
        {market==='CN'&&<button aria-pressed={mode==='flow'} onClick={()=>setMode('flow')}>主力净流入</button>}
      </div>
      {mode==='live'?<><MarketRankings model={model} market={market} refresh={refresh} favorites={favorites} onBusy={setBusy} onKind={closeMembers}
        onOpen={onOpen} onFavorite={onFavorite} onScan={onScan} onMembers={setMemberOf}/>
      {memberOf&&<MarketMembers board={memberOf} onClose={closeMembers} onEmotion={item=>select('emotion',item)}
        onOpen={onOpen} onFavorite={onFavorite} onScan={onScan}/>}
      </>:<IndustryLiquidity key={mode} market={market} refresh={refresh} flow={mode==='flow'}/>}
    </>}
    {tab==='board'&&market==='CN'&&<BoardSection key={refresh} onOpen={onOpen}/>}
    {tab==='emotion'&&<>
      <MarketEmotion market={market} board={board} refresh={refresh} clear={()=>setBoard(null)}/>
      {market==='US'&&!board&&<MarketAnalytics key={refresh} market={market} onOpen={onOpen}/>}
    </>}
  </section>;
}
