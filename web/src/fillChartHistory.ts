import {fillWindow} from './chartFeed';
import {marketDateWindow} from './historyTools';
import type {Bar} from './indicators';

export type FillChartTarget = {symbol:string; day:string; period:'5m'|'1d'; contract:boolean};

export async function readFillDay(symbol:string, day:string, period:string, mode:string, signal:AbortSignal,days=1):Promise<Bar[]> {
 const range=marketDateWindow(day,symbol.startsWith('US.'));
 if (!range) throw Error('成交日期无效');
 if(days>1)range.from-=(days-1)*86400;
 const response=await fetch(fillWindow(symbol,period,mode,range),{signal});
 const data=await response.json();
 if (!response.ok) throw Error(typeof data.detail==='string'?data.detail:'历史行情查询失败');
 return data.bars;
}
