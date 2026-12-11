import type {IChartApi,MouseEventParams,Time} from 'lightweight-charts';
import type {addMainCandles} from './mainCandleSeries';

type Target={
 chart:IChartApi;
 candle:ReturnType<typeof addMainCandles>;
 showFreeCrosshair:(x:number|null)=>void;
 freeCrosshair:HTMLDivElement;
};
type Engine={
 link_register(id:number):void;
 link_remove(id:number):void;
 link_ready(id:number,ready:boolean,now:number):void;
 link_defer(id:number,now:number):void;
 link_busy():boolean;
 link_enter():boolean;
 link_enter_range(id:number,interaction:boolean,now:number):boolean;
 link_receive_range(source:number,target:number,now:number):boolean;
 link_can_project(target:number):boolean;
 link_leave():void;
};
type TimeRange=Parameters<ReturnType<IChartApi['timeScale']>['setVisibleRange']>[0];

export function createChartLinks(module:WebAssembly.Module,now=()=>performance.now()){
 const targets=new Map<number,Target>();
 const state=new WebAssembly.Instance(module,{canvas:{rect(){},label(){}}}).exports as unknown as Engine;
 return {
  get:(id:number)=>targets.get(id),
  set(id:number,target:Target){targets.set(id,target);state.link_register(id)},
  delete(id:number){targets.delete(id);state.link_remove(id)},
  ready(id:number,value:boolean){state.link_ready(id,value,now())},
  defer(id:number){state.link_defer(id,now())},
  busy:()=>Boolean(state.link_busy()),
  cross(source:number,event:MouseEventParams<Time>){
   if(!state.link_enter())return;
   try{
    for(const [id,target] of targets){
     if(id===source)continue;
     const x=event.time===undefined?null:target.chart.timeScale().timeToCoordinate(event.time);
     const price=event.point&&state.link_can_project(id)?target.candle.coordinateToPrice(event.point.y):null;
     if(price!==null&&x!==null&&event.time!==undefined){
      target.chart.setCrosshairPosition(price,event.time,target.candle);
      target.showFreeCrosshair(x);
     }else{
      target.chart.clearCrosshairPosition();target.showFreeCrosshair(null);
     }
    }
   }finally{state.link_leave()}
  },
  range(source:number,range:TimeRange|null,interaction:boolean){
   if(!range||!state.link_enter_range(source,interaction,now()))return;
   try{
    for(const [id,target] of targets){
     if(state.link_receive_range(source,id,now())){
      // The target may be changing to a dated series with another calendar.
      try{target.chart.timeScale().setVisibleRange(range)}catch{}
     }
    }
   }finally{state.link_leave()}
  },
 };
}

const groups=new WeakMap<WebAssembly.Module,ReturnType<typeof createChartLinks>>();
export function linkedCharts(module:WebAssembly.Module){
 let group=groups.get(module);
 if(!group){group=createChartLinks(module);groups.set(module,group)}
 return group;
}
