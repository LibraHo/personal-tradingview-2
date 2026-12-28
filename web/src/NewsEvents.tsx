import {useEffect,useState,type RefObject} from 'react';
import type {IChartApi,UTCTimestamp} from 'lightweight-charts';
import type {Bar} from './indicators';
import './newsEvents.css';

type Item={symbol:string;title:string;day:string;anchor?:string;kind:string;topic:string};
type Props={symbol:string;chart:RefObject<IChartApi|null>;bars:Bar[]};
type Pin={x:number;key:string;stories:Item[]};

export default function NewsEvents({symbol,chart,bars}:Props){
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
       const q=new URLSearchParams({symbol,important:'true',limit:'200'});
       const res=await fetch('/api/news/events?'+q,{signal:cancel.signal,cache:'no-store'});
       if(res.status===404){setStories([]);setState('未收录该标的');return}
       if(!res.ok)throw Error();
       const {rows}=await res.json();
       if(!cancel.signal.aborted){setStories(rows);setState(rows.length?'':'暂无重要事件')}
     }catch{if(!cancel.signal.aborted)setState('新闻暂不可用')}
     finally{fetching=false}
   }
   void load();
   const timer=setInterval(load,60000);
   document.addEventListener('visibilitychange',load);
   return()=>{cancel.abort();clearInterval(timer);document.removeEventListener('visibilitychange',load)};
 },[symbol]);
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
 const chartPage='/news/chart?'+new URLSearchParams({symbol});
 return <div className="market-event-layer" style={{height:markers.height||'75%'}}>
   {markers.pins.map(p=>{
     const earnings=p.stories.some(e=>e.kind==='EARNINGS');
     const risk=p.stories.some(e=>e.topic==='风险');
     return <button type="button" className={'market-event-pin '+(risk?'risk':earnings?'earnings':'')}
       key={p.key} style={{left:Math.max(17,p.x)}} title={p.stories.map(e=>e.title).join('\n')}
       aria-label={p.key+' 重要事件 '+p.stories.length+' 条'} aria-expanded={selected===p.key}
       onClick={()=>select(p.key===selected?'':p.key)}>{risk?'险':earnings?'财':'新'}{p.stories.length>1?p.stories.length:''}</button>
   })}
   {active?<section className="market-event-card">
     <header>重要事件 · {active.stories.length} 条<button onClick={()=>select('')} aria-label="收起新闻">×</button></header>
     {active.stories.map((e,i)=><a key={i} href={chartPage+'&'+new URLSearchParams({day:e.day,title:e.title})}>
       <small>{e.day} · {e.topic}</small>{e.title}</a>)}
     <a href={chartPage}>查看日线与事件后表现 →</a>
   </section>:<a className="market-event-more" href={chartPage}>{state||'事件图表 · '+stories.length+' 条'} ↗</a>}
 </div>
}
