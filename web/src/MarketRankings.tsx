import {useEffect,useRef} from 'react';
import {mountRankings,rankingsModel} from './rankingsHost';

type Props=ReturnType<Parameters<typeof mountRankings>[3]>&{model:ReturnType<typeof rankingsModel>;market:string;refresh:number;favorites:string[]};
export default function MarketRankings(props:Props){
  const root=useRef<HTMLDivElement>(null),host=useRef<ReturnType<typeof mountRankings>|null>(null);
  const current=useRef(props);
  current.current=props;
  useEffect(()=>{
    host.current=mountRankings(root.current!,props.model,props.market,()=>current.current);
    return ()=>{host.current?.dispose();host.current=null};
  },[props.model,props.market]);
  useEffect(()=>{host.current?.favorites(props.favorites)},[props.favorites,props.model,props.market]);
  useEffect(()=>{host.current?.load()},[props.refresh,props.model,props.market]);
  return <div ref={root} style={{display:'contents'}}/>;
}
