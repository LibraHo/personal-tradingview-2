// Reference behavior from the V1 main chart event handlers.
export function referenceLinks(now:()=>number){
 const targets=new Map<number,any>();
 let busy=false;
 return {
  set(id:number,target:any){targets.set(id,{...target,ready:false,suppressSyncUntil:Infinity})},
  ready(id:number,value:boolean){
   const target=targets.get(id);
   if(value && (!target.ready || !Number.isFinite(target.suppressSyncUntil)))target.suppressSyncUntil=now()+350;
   target.ready=value;
  },
  cross(source:number,event:any){
   if(busy)return;
   busy=true;
   try{
    for(const [id,target] of targets){
     if(id===source)continue;
     const x=event.time===undefined?null:target.chart.timeScale().timeToCoordinate(event.time);
     const price=event.point&&target.ready?target.candle.coordinateToPrice(event.point.y):null;
     if(price!==null&&x!==null&&event.time!==undefined){
      target.chart.setCrosshairPosition(price,event.time,target.candle);target.showFreeCrosshair(x);
     }else{
      target.chart.clearCrosshairPosition();target.showFreeCrosshair(null);
     }
    }
   }finally{busy=false}
  },
  range(id:number,r:any,interaction:boolean){
   const source=targets.get(id);
   if(busy||!r||!source?.ready||!interaction||now()<source.suppressSyncUntil)return;
   busy=true;
   try{
    for(const [k,target] of targets){
     if(k!==id&&target.ready){
      target.suppressSyncUntil=now()+350;
      try{target.chart.timeScale().setVisibleRange(r)}catch{}
     }
    }
   }finally{busy=false}
  }
 };
}
