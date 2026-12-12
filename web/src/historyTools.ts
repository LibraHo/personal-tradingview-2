import {pageProgress} from './chartFeed';
import type {Bar} from './indicators';
type Page={bars:Bar[];next_before:number;has_more:boolean};
export async function backfillHistory({before,target,fetchPage,onPage,stopped,maxPages=120}:{before:number;target?:number;fetchPage:(before:number)=>Promise<Page>;onPage:(page:Page)=>void;stopped:()=>boolean;maxPages?:number}){
 let cursor=before,hasMore=true,pages=0;
 while(pages<maxPages){
  const page=await fetchPage(cursor);
  if(stopped())return {before:cursor,hasMore,cancelled:true};
  const next=Number(page.next_before);
  const progress=pageProgress(cursor,next,Boolean(page.has_more),target);
  hasMore=progress>=2;
  if(progress!==0)cursor=next;
  onPage({...page,next_before:cursor,has_more:hasMore});pages++;
  if(progress!==3)break;
 }
 return {before:cursor,hasMore,cancelled:false};
}
export {visibleExtremes,marketDateWindow} from './chartFeed';
