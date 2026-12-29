import {useEffect,useRef,useState,type RefObject} from 'react';
import type {IChartApi,UTCTimestamp} from 'lightweight-charts';
import type {Bar} from './indicators';
import './newsEvents.css';

import {Details,type Story as Item,type FocusStory} from './MarketNews';
type Props={symbol:string;chart:RefObject<IChartApi|null>;bars:Bar[];target?:FocusStory|null};
type Pin={x:number;key:string;stories:Item[]};

export default function NewsEvents({symbol,chart,bars,target}:Props){
 const located=useRef<FocusStory|null>(null);
 const [expanded,expand]=useState<Item>();
 const [stories,setStories]=useState<Item[]>([]);
 const [state,setState]=useState('读取事件中…');
 const [markers,place]=useState<{pins:Pin[];height:number}>({pins:[],height:0});
 const [selected,select]=useState('');
 useEffect(()=>{
   const cancel=new AbortController();
   let fetching=false;
   async function load(){
     if(document.hidden||fetching)return;
     fetching=true;
     try{
       const q=new URLSearchParams({symbol,limit:'200'});if(!target)q.set('important','true');
       const res=await fetch('/api/news/events?'+q,{signal:cancel.signal,cache:'no-store'});
       if(res.status===404){setStories([]);setState('未收录该标的');return}
       if(!res.ok)throw Error();
       const {rows}=await res.json();
       if(!cancel.signal.aborted){setStories(rows.filter((e:Item)=>e.important||e.title===target?.title));setState(rows.length?'':'暂无重要事件')}
     }catch{if(!cancel.signal.aborted)setState('新闻暂不可用')}
     finally{fetching=false}
   }
   void load();
   const timer=setInterval(load,60000);
   document.addEventListener('visibilitychange',load);
   return()=>{cancel.abort();clearInterval(timer);document.removeEventListener('visibilitychange',load)};
 },[symbol,target]);
 useEffect(()=>{
  if(!target)return;
  select('*');expand(undefined);
 },[target]);
 useEffect(()=>{
  if(!target||!stories.length||located.current===target)return;
  const e=stories.find(e=>e.title===target.title&&(!target.day||e.day===target.day));
  if(e){located.current=target;expand(e);select('*')}
 },[target,stories]);
 const anchor=expanded?.anchor;
 useEffect(()=>{
  if(!anchor)return;
  const i=bars.findIndex(b=>b.trade_date===anchor);
  if(i<0)return;
  const timer=setTimeout(()=>{
    const ts=chart.current?.timeScale(),view=ts?.getVisibleLogicalRange();
    if(!ts||!view||i>=view.from+3&&i<=view.to-3)return;
    const span=Math.min(110,Math.max(30,view.to-view.from));
    ts.setVisibleLogicalRange({from:i-span*.55,to:i+span*.45});
  },160);
  return()=>clearTimeout(timer);
 },[anchor,bars[0]?.time,chart]);

 useEffect(()=>{
   const days=new Map<string,Item[]>();
   const anchors=new Map<string,number>();
   for(const b of bars)if(!anchors.has(b.trade_date))anchors.set(b.trade_date,b.time);
   for(const story of stories){
     if(!story.anchor||story.symbol!==symbol||!anchors.has(story.anchor))continue;
     const k=story.anchor;
     days.set(k,[...(days.get(k)||[]),story]);
   }
   let frame=0,unwatch=()=>{};
   function watch(){
     const api=chart.current;
     if(!api){frame=requestAnimationFrame(watch);return}
     const scale=api.timeScale();
     function paint(){
       if(!api||chart.current!==api)return;
       const height=api.panes()[0]?.getHeight()||0;
       const pins:Pin[]=[];
       for(const [key,items] of days){
         const x=scale.timeToCoordinate(anchors.get(key)! as UTCTimestamp);
         if(x!==null&&x>=0&&x<=scale.width())pins.push({x,key,stories:items});
       }
       pins.sort((a,b)=>a.x-b.x);
       const packed:Pin[]=[];
       for(const pin of pins){
         const last=packed.at(-1);
         if(last&&pin.x-last.x<35)last.stories.push(...pin.stories);
         else packed.push({...pin,stories:[...pin.stories]});
       }
       place({pins:packed,height});
     }
     const update=()=>{cancelAnimationFrame(frame);frame=requestAnimationFrame(paint)};
     scale.subscribeVisibleLogicalRangeChange(update);
     scale.subscribeSizeChange(update);
     update();
     unwatch=()=>{scale.unsubscribeVisibleLogicalRangeChange(update);scale.unsubscribeSizeChange(update)};
   }
   watch();
   return()=>{cancelAnimationFrame(frame);unwatch()};
 },[bars,stories,chart,symbol]);
 const active=markers.pins.find(p=>p.key===selected);
 const highlighted=expanded?markers.pins.find(p=>p.stories.some(e=>e.day===expanded.day&&e.title===expanded.title)):active;
 const leftCard=highlighted&&highlighted.x>(chart.current?.timeScale().width()??0)/2;

 return <div className="market-event-layer" style={{height:markers.height||'75%'}}>
   {highlighted&&selected&&<div className="event-guide" style={{left:highlighted.x}}/>}
   {markers.pins.map(p=>{
     const earnings=p.stories.some(e=>e.kind==='EARNINGS');
     const risk=p.stories.some(e=>e.topic==='风险');
     return <button type="button" className={'market-event-pin '+(risk?'risk':earnings?'earnings':'')}
       key={p.key} style={{left:Math.max(17,p.x)}} title={p.stories.map(e=>e.title).join('\n')}
       aria-label={p.key+' 重要事件 '+p.stories.length+' 条'} aria-expanded={selected===p.key||!!selected&&highlighted===p}
       onClick={()=>{expand(p.stories.length===1?p.stories[0]:undefined);select(p.key===selected?'':p.key)}}>{risk?'险':earnings?'财':'新'}{p.stories.length>1?p.stories.length:''}</button>
   })}
   {selected==='*'||active?<section className="market-event-card" style={leftCard?{left:"2%",right:"auto"}:undefined}>
     <div className="news-title"><strong>重要事件</strong><small>{expanded?.anchor||active?.key||symbol}</small>
      {expanded&&<button onClick={()=>expand(undefined)}>列表</button>}
      <button onClick={()=>{select('');expand(undefined)}} aria-label="收起新闻">×</button></div>
     {expanded?<><small>{expanded.day} · {expanded.topic}</small><strong>{expanded.title}</strong>
      <Details item={expanded}/></>:<>
      {!stories.length&&<small>{state}</small>}
      {(active?.stories||stories).map((e,i)=><button className="event-link" key={i} onClick={()=>expand(e)}>
       <small>{e.day} · {e.topic}</small>{e.title}</button>)}</>}
   </section>:<button className="market-event-more" onClick={()=>{expand(undefined);select('*')}}>{state||'重要事件 · '+stories.length+' 条'}</button>}
 </div>
}
