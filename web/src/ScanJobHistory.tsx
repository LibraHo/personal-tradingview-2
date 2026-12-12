import {useLayoutEffect,useMemo,useRef} from 'react';
import {controlsHtml,historyHtml,historyRows,type Operation} from './scanHistoryModel';

export {formatScanTime} from './scanHistoryModel';
type Job = Record<string,any>;
type Control = (id:string,action:Operation)=>void;

function pressed(target:EventTarget|null){
  return target instanceof HTMLButtonElement && !target.disabled ? target : null;
}

// Keep the current row and action button in the DOM when polling or reordering jobs.
// In particular the scroll container and keyboard focus survive price/status refreshes.
function sync(parent:Element, source:Element) {
  const key=(node:Node)=>node instanceof HTMLElement
    ? node.dataset.action ?? (node.tagName==='TR'?node.querySelector('.scan-job-id')?.textContent:null)
    : null;
  const keyed=new Map(Array.from(parent.childNodes).flatMap(node=>{
    const id=key(node);return id!=null?[[id,node] as const]:[];
  }));
  let cursor=parent.firstChild;
  for(const next of Array.from(source.childNodes)){
    const id=key(next);
    const old=id!=null?keyed.get(id):cursor&&key(cursor)==null?cursor:null;
    if(!old||old.nodeName!==next.nodeName){
      parent.insertBefore(next,cursor);
      continue;
    }
    if(old!==cursor)parent.insertBefore(old,cursor);
    cursor=old.nextSibling;
    if(old.isEqualNode(next))continue;
    if(old instanceof Element && next instanceof Element){
      for(const name of old.getAttributeNames())if(!next.hasAttribute(name)&&!(name==='open'&&old.tagName==='DETAILS'))old.removeAttribute(name);
      for(const {name,value} of Array.from(next.attributes))if(old.getAttribute(name)!==value)old.setAttribute(name,value);
      sync(old,next);
    }else old.nodeValue=next.nodeValue;
  }
  while(cursor){const after=cursor.nextSibling;parent.removeChild(cursor);cursor=after}
}

export function useMarkup<T extends HTMLElement>(html:string) {
  const ref=useRef<T>(null);
  useLayoutEffect(()=>{
    const source=document.createElement('div');
    source.innerHTML=html;
    sync(ref.current!,source);
  },[html]);
  return ref;
}

export function JobControls({job,busy,onControl}:{job:Job;busy:boolean;onControl:Control}) {
  const root=useMarkup<HTMLDivElement>(controlsHtml(job.status,busy));
  return <div ref={root} className="scan-job-actions" role="group" aria-label="任务操作" onClick={event=>{
    const action=pressed(event.target)?.dataset.action;
    if(action)onControl(job.id,action as Operation);
  }}/>;
}

export default function ScanJobHistory({jobs,selectedId,busy,onSelect,onControl,hasMore,isOlder,onOlder,onLatest}:{
  jobs:Job[];selectedId?:string;busy:boolean;hasMore:boolean;isOlder:boolean;onOlder:()=>void;onLatest:()=>void;onSelect:(id:string)=>void;onControl:Control;
}) {
  const rows=useMemo(()=>historyRows(jobs),[jobs]);
  const html=useMemo(()=>historyHtml(rows,selectedId,busy,hasMore,isOlder),[rows,selectedId,busy,hasMore,isOlder]);
  const root=useMarkup<HTMLElement>(html);
  return <section ref={root} className="scan-job-history" aria-label="扫描任务记录" onClick={event=>{
    const button=pressed(event.target),action=button?.dataset.action;
    if(action==='older'){onOlder();return}
    if(action==='latest'){onLatest();return}
    const index=button?.closest<HTMLElement>('tr[data-index]')?.dataset.index;
    if(index===undefined||!action)return;
    const id=rows[Number(index)].id;
    if(action==='select')onSelect(id);
    else onControl(id,action as Operation);
  }}/>;
}
