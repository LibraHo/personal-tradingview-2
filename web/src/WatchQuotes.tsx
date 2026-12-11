import {useLayoutEffect,useRef} from 'react';
import {mountWatchQuotes,type QuoteListProps} from './watchQuoteRows';

export default function WatchQuotes(props:QuoteListProps) {
  const root=useRef<HTMLDivElement>(null);
  const list=useRef<ReturnType<typeof mountWatchQuotes>|null>(null);
  useLayoutEffect(()=>{
    list.current=mountWatchQuotes(root.current!);
    return ()=>{list.current?.dispose();list.current=null};
  },[]);
  useLayoutEffect(()=>list.current?.update(props),[props]);
  return <div className="symbol-list quote-list" role="region" aria-label="自选股票列表" tabIndex={0} ref={root}/>;
}
