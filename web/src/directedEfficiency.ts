import {directedEfficiency} from './indicatorMath';
import type {Bar} from './indicators';

export function barCloseTime(bar:Bar,minutes:number){
 return bar.bar_label==='end'?bar.time:bar.time+minutes*60;
}

export function hourlyEfficiency(bars:Bar[],minutes:number,now:number){
 const result=Array<number|null>(bars.length).fill(null);
 const step=minutes*60,period=60/minutes;
 if(!Number.isInteger(period)||period<1)return result;
 let closes:number[]=[],start=0,previous=0,day='';
 function flush(){
  if(closes.length<=period)return;
  directedEfficiency(closes,period).forEach((value,i)=>{result[start+i]=value});
 }
 for(const [i,bar] of bars.entries()){
  const closeAt=barCloseTime(bar,minutes);
  if(closeAt>now)break;
  const regular=bar.session==='regular';
  const tradeDay=bar.trade_date||bar.session_date;
  if(!regular||tradeDay!==day||closeAt-previous!==step){
   flush();
   closes=[];
  }
  if(regular){
   if(!closes.length)start=i;
   closes.push(bar.close);
  }
  previous=closeAt;
  day=tradeDay;
 }
 flush();
 return result;
}
