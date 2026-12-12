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
 link_enter_cross(id:number):boolean;
 link_cross_action(target:number,x:number,price:number):0|1|2;
 link_enter_range(id:number,interaction:boolean,now:number):boolean;
 link_receive_range(target:number,now:number):boolean;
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
   if(!state.link_enter_cross(source))return;
   try{
    for(const [id,target] of targets){
     let x=NaN,price=NaN;
     if(event.point&&event.time!==undefined&&state.link_can_project(id)){
      try{
       x=target.chart.timeScale().timeToCoordinate(event.time)??NaN;
       if(Number.isFinite(x))price=target.candle.coordinateToPrice(event.point.y)??NaN;
      }catch{/* The target's scale may be rebuilding. */}
     }
     const action=state.link_cross_action(id,x,price);
     if(!action)continue;
     if(action===2&&event.time!==undefined){
      try{
       target.chart.setCrosshairPosition(price,event.time,target.candle);
       target.showFreeCrosshair(x);
       continue;
      }catch{/* Clear this pane without interrupting other targets. */}
     }
     try{target.chart.clearCrosshairPosition()}catch{}
     target.showFreeCrosshair(null);
    }
   }finally{state.link_leave()}
  },
  range(source:number,range:TimeRange|null,interaction:boolean){
   if(!range||!state.link_enter_range(source,interaction,now()))return;
   try{
    for(const [id,target] of targets){
     if(state.link_receive_range(id,now())){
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
