import {useId,useLayoutEffect,useRef} from 'react';
import {mountSecuritySearch,type SearchProps} from './securitySearchHost';

export default function StockSearch(props:SearchProps){
 const id=useId(),root=useRef<HTMLDivElement>(null);
 const host=useRef<ReturnType<typeof mountSecuritySearch>|null>(null);
 const latest=useRef(props);latest.current=props;
 useLayoutEffect(()=>{
  host.current=mountSecuritySearch(root.current!,id,latest.current);
  return ()=>{host.current?.dispose();host.current=null};
 },[id]);
 useLayoutEffect(()=>host.current?.update(props),[props]);
 return <div className="stock-search" ref={root}/>;
}
