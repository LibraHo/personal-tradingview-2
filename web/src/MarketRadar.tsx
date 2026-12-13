import {useState} from 'react';
import './market-radar.css';
import IndustryLiquidity from './IndustryLiquidity';
import LimitBoard from './LimitBoard';
import MarketMembers from './MarketMembers';
import MarketRankings from './MarketRankings';
import {rankingsModel} from './rankingsHost';
import MarketEmotion from './MarketEmotion';
import MarketAnalytics from './MarketAnalytics';

export type RadarItem={symbol:string;name:string;instrument?:string;change?:number|null;turnover?:number|null;up?:number|null;down?:number|null;flat?:number|null;leader?:string};
type Props={market:'US'|'CN';view:'radar'|'emotion';emotionBoard:RadarItem|null;onShowEmotion:(item:RadarItem|null)=>void;favorites:string[];onFavorite:(item:RadarItem)=>void;onOpen:(item:RadarItem)=>void;onScan:(name:string,items:RadarItem[])=>void};
export default function MarketRadar({market,view,emotionBoard,onShowEmotion,favorites,onFavorite,onOpen,onScan}:Props){
  const [tab,setTab]=useState<'rank'|'board'|'liquidity'>('rank');
  const boardTab=tab==='board';
  const liquidity=view==='radar'&&tab==='liquidity';
  const showBoard=market==='CN'&&view==='radar'&&boardTab;
  const [model]=useState(rankingsModel);
  const [busy,setBusy]=useState(false),[refresh,setRefresh]=useState(0);
  const [memberOf,setMemberOf]=useState<RadarItem|null>(null);
  const closeMembers=()=>setMemberOf(null);
  return <section className="market-radar" aria-label={view==='radar'?'板块雷达':'市场情绪'}>
    <header className="radar-header"><div><span>{market==='CN'?'沪深 A 股':'美股'}市场</span><h2>{view==='radar'?'板块雷达':'市场情绪'}</h2></div><button disabled={view==='radar'&&!showBoard&&!liquidity&&busy} onClick={()=>setRefresh(n=>n+1)}>刷新</button></header>
    {view==='radar'&&<div className="lb-nav" aria-label="板块雷达栏目">
      <button aria-pressed={!showBoard&&!liquidity} onClick={()=>setTab('rank')}>板块排行</button>
      <button aria-pressed={liquidity} onClick={()=>setTab('liquidity')}>行业流动性</button>
      {market==='CN'&&<button aria-pressed={showBoard} onClick={()=>setTab('board')}>打板行情</button>}
    </div>}
    {liquidity?<IndustryLiquidity key={market} market={market} refresh={refresh}/>:showBoard?<LimitBoard refresh={refresh} onOpen={onOpen}/>:view==='radar'?<>
      <MarketRankings model={model} market={market} refresh={refresh} favorites={favorites} onBusy={setBusy} onKind={closeMembers}
        onOpen={onOpen} onFavorite={onFavorite} onScan={onScan} onMembers={setMemberOf}/>
      {memberOf&&<MarketMembers board={memberOf} onClose={closeMembers} onEmotion={onShowEmotion} onOpen={onOpen} onFavorite={onFavorite} onScan={onScan}/>}
    </>:<>
      <MarketEmotion market={market} board={emotionBoard} refresh={refresh} clear={()=>onShowEmotion(null)}/>
      <MarketAnalytics market={market} onOpen={onOpen}/>
    </>}
  </section>;
}
