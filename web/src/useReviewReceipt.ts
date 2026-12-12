import {useLayoutEffect,useMemo,useRef} from 'react';
import {reviewModel,type ReviewMarket} from './reviewClient';

// A write can finish after the editor unmounts. Keep its original callback
// bound to that visit, even when the user returns to the same record.
export function useReviewReceipt(market:ReviewMarket,page:string,record:string,form?:string|null,offset=0){
 const origin=useMemo(()=>({kind:form===undefined?'journal':'ledger',market,page,record,form,offset}),[market,page,record,form,offset]);
 const active=useRef<typeof origin|null>(null);
 useLayoutEffect(()=>{
  active.current=origin;
  return()=>{active.current=null};
 },[origin]);
 return ()=>reviewModel<{apply:boolean;reload:boolean}>('writeReceipt',{
  origin,current:active.current,sameVisit:active.current===origin,
 });
}
