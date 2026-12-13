import {directional,macd} from './indicatorMath';
import type {Bar} from './indicators';

export const DAILY=1440;
export const defaults={small:5,large:30,fast:12,slow:26,signal:9,bFast:12,bSlow:26,bSignal:9,
  pivot:2,near:.25,window:20,zero:3,cross:4,strength:.15,er:.25,adx:20,votes:3};
export type Options=typeof defaults;
export type Point={dif:number;dea:number;h:number};
type State=Point&{fast:number;slow:number};
export type Event={i:number;label:string;side:number;from?:number;peak?:number;fromPrice?:number;peakPrice?:number;big:boolean};
export function trial(price:number,base:State|null,o:Options){
  const a=2/(1+o.bFast),b=2/(1+o.bSlow),s=2/(1+o.bSignal);
  const fast=base?base.fast+a*(price-base.fast):price;
  const slow=base?base.slow+b*(price-base.slow):price;
  const dif=fast-slow,dea=base?base.dea+s*(dif-base.dea):0;
  const critical=base&&a!==b&&s!==1?(base.dea-(1-a)*base.fast+(1-b)*base.slow)/(a-b):null;
  return {fast,slow,dif,dea,h:dif-dea,critical};
}

const clocks=[new Intl.DateTimeFormat('en-GB',{timeZone:'Asia/Shanghai',hourCycle:'h23',hour:'2-digit',minute:'2-digit'}),
 new Intl.DateTimeFormat('en-GB',{timeZone:'America/New_York',hourCycle:'h23',hour:'2-digit',minute:'2-digit'})];
export function timing(bar:Bar,o:Options,us:boolean){
  const start=bar.time-(bar.bar_label==='end'?60*o.small:0);
  const [h,m]=clocks[+us].format(start*1000).split(':').map(Number);
  const minute=h*60+m;
  if(o.large===DAILY){
    const close=us?960:900;
    const regular=minute>=570&&minute<close&&(us||minute<690||minute>=780);
    const end=Math.min(minute+o.small,!us&&minute<690?690:close);
    return {end:start+60*(end-minute),finish:start+60*(close-minute),skip:!regular};
  }
  const cuts=us?[0,240,570,960,1200,1440]:[0,570,690,780,900,1440];
  const k=cuts.findIndex(t=>t>minute),offset=(minute-cuts[k-1])%o.large;
  const remaining=Math.min(o.large-offset,cuts[k]-minute);
  return {end:start+60*Math.min(o.small,remaining),finish:start+60*remaining};
}
const cross=(a:number,b:number)=>a<=0&&b>0?1:a>=0&&b<0?-1:0;
const name=(side:number)=>side===1?'金叉':'死叉';

function structures(records:{bar:Bar;p:Point;i:number}[],n:number,big:boolean,events:Event[]){
  for(const side of [1,-1]){
    const title=side===1?'顶':'底';
    const value=(j:number)=>side===1?records[j].bar.high:-records[j].bar.low;
    let previous=-1,dull=false,chain=0,active=-1;
    for(let k=0;k<records.length;k++){
      const {i,p}=records[k];
      if(active>=0&&side*(p.dif-records[active].p.dif)>=0){
        events.push({i,label:title+'背离失效',side,big});active=-1;chain=0;
      }
      if(previous>=0){
        const weak=side*(p.dif-records[previous].p.dif)<0;
        if(value(k)>value(previous)&&weak&&!dull){
          events.push({i,label:title+'部钝化',side,big});dull=true;
        }else if(dull&&!weak){
          events.push({i,label:title+'部钝化消失',side,big});dull=false;
        }
      }
      if(k<2*n)continue;
      const j=k-n;
      let pivot=true;
      for(let r=j-n;r<=k;r++)if(r!==j&&value(r)>=value(j)){pivot=false;break}
      if(!pivot)continue;
      const peak=records[j].i;
      events.push({i,peak,label:'局部'+title,side,big});
      if(previous>=0&&value(j)>value(previous)&&side*(records[j].p.dif-records[previous].p.dif)<0){
        chain++;
        events.push({i,peak,from:records[previous].i,fromPrice:side*value(previous),peakPrice:side*value(j),label:(chain>1?'连续'+chain+'次':'')+title+'背离',side,big});
        active=previous;
      }else chain=0;
      previous=j;dull=false;
    }
  }
}

export function calculate(bars:Bar[],o:Options,us:boolean,now:number,history:Bar[]=[]){
  const small=macd(bars.map(b=>b.close),o.fast,o.slow,o.signal);
  const atr=directional(bars,false,14,1).main;
  const adx=directional(bars,true,14,1).adx;
  const events:Event[]=[];
  const confirmed:{bar:Bar;p:Point;i:number}[]=[],short:typeof confirmed=[];
  let base:State|null=null,finish=0,seen=0,merged:Bar|undefined;
  for(const bar of history){
    base=trial(bar.close,base,o);
    confirmed.push({bar,p:base,i:-1});
  }
  let prevH=base?.h??0,v=0,maxH=0,near=0,prevSmall=0,lastSmall=0,lastBig=0;
  let bigIndex=-1,smallIndex=-1,opposed=false,rejoined=false;
  const rows=bars.map((bar,i)=>{
    const t=timing(bar,o,us);
    if(!t.skip&&finish!==t.finish){
      finish=t.finish;seen=0;merged={...bar};
    }
    if(!t.skip){
      merged!.high=Math.max(merged!.high,bar.high);
      merged!.low=Math.min(merged!.low,bar.low);
      merged!.close=bar.close;
    }
    const done=!t.skip&&t.end<=now,settled=done&&t.end===finish;
    const live=trial(bar.close,base,o);
    const s={dif:small.macd[i],dea:small.signal[i],h:small.hist[i]};
    const velocity=live.h-prevH,acceleration=velocity-v;
    const direction=base?Math.sign(base.h):0;
    const turn=cross(prevH,live.h),sc=cross(prevSmall,s.h);
    const threshold=o.near*maxH;
    const nearLabel=Math.abs(live.h)<=threshold&&live.h*velocity<0?(live.h<0?'接近上穿':'接近下穿'):'';
    if(done){
      short.push({bar,p:s,i});
      if(sc){
        events.push({i,label:name(sc),side:sc,big:false});
        lastSmall=sc;smallIndex=i;
      }
      if(turn){
        near=0;
        if(base&&!settled&&turn!==direction){
          seen=turn;events.push({i,label:'试算'+name(turn),side:turn,big:true});
        }
      }else if(near&&near*velocity<0){
        events.push({i,label:name(near)+'失败·折返',side:near,big:true});near=0;
      }else if(!near&&Math.abs(live.h)<=threshold&&live.h*velocity<0){
        near=-Math.sign(live.h);events.push({i,label:near>0?'接近上穿':'接近下穿',side:near,big:true});
      }
      maxH=Math.max(Math.abs(live.h),maxH*.95);
      if(settled){
        const bc=base?cross(base.h,live.h):0;
        if(seen&&bc!==seen)events.push({i,label:name(seen)+'撤销',side:seen,big:true});
        if(bc){
          opposed=false;rejoined=false;
          events.push({i,label:'确认'+name(bc),side:bc,big:true});lastBig=bc;bigIndex=i;
        }
        base=live;
        confirmed.push({bar:{...merged!},p:live,i});
      }
      if(base&&base.h*s.h<0){opposed=true;rejoined=false}
      if(opposed&&sc&&sc===Math.sign(base?.h??0)){
        rejoined=true;opposed=false;
        events.push({i,label:sc>0?'回调后二次金叉':'反弹后二次死叉',side:sc,big:false});
      }
      prevH=live.h;v=velocity;prevSmall=s.h;
    }
    let zeros=0,crosses=0,distance=0;
    const start=Math.max(0,i-o.window);
    for(let j=start+1;j<=i;j++){
      if(cross(small.macd[j-1],small.macd[j]))zeros++;
      if(cross(small.hist[j-1],small.hist[j]))crosses++;
      distance+=Math.abs(bars[j].close-bars[j-1].close);
    }
    const er=distance?Math.abs(bar.close-bars[start].close)/distance:0;
    const strength=atr[i]?Math.abs(s.dif)/atr[i]!:null;
    const votes=+(zeros>=o.zero)+ +(crosses>=o.cross)+ +(er<=o.er)+
      +(strength!==null&&strength<=o.strength)+ +(adx[i]!==null&&adx[i]!<=o.adx);
    const bias=base?Math.sign(base.h):0;
    const aligned=bias&&bias===Math.sign(s.h);
    const joint=!bias?'等待大周期确认':aligned?
      (lastSmall===lastBig&&smallIndex===bigIndex&&bigIndex>=0?'同步'+name(bias):
      rejoined?(bias>0?'回调后二次金叉':'反弹后二次死叉'):
      bias>0?'双周期偏多':'双周期偏空'):bias>0?'大多 · 小周期回调':'大空 · 小周期反弹';
    return {bar,s,live,nextCritical:settled?trial(bar.close,live,o).critical:live.critical,confirmed:base as State|null,settled,done,finish,end:t.end,velocity,acceleration,
      direction,joint,nearLabel,zeros,crosses,er,strength,adx:adx[i],votes,chop:i>=o.window&&votes>=o.votes,
      count:confirmed.length};
  });
  structures(short,o.pivot,false,events);
  structures(confirmed,o.pivot,true,events);
  events.sort((a,b)=>a.i-b.i);
  return {rows,events:events.filter(e=>e.i>=0),confirmed};
}
