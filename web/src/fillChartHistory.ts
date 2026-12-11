import {marketDateWindow} from './historyTools';
import type {Bar} from './indicators';

export type FillChartTarget = {symbol:string; day:string; period:'5m'|'1d'; contract:boolean};

export async function readFillDay(symbol:string, day:string, period:string, mode:string, signal:AbortSignal):Promise<Bar[]> {
 const range=marketDateWindow(day,symbol.startsWith('US.'));
 if (!range) throw Error('成交日期无效');
 const end=Math.min(range.to,Math.floor(Date.now()/1000));
 const params=new URLSearchParams({symbol,period,mode,adjustment:'none',start:String(range.from),end:String(end)});
 const response=await fetch('/api/bars/window?'+params,{signal});
 const data=await response.json();
 if (!response.ok) throw Error(typeof data.detail==='string'?data.detail:'历史行情查询失败');
 return data.bars;
}
