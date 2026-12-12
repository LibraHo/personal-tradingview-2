import {candleSettings} from './candleSettingsModel';
import type {CandlestickSeriesOptions} from 'lightweight-charts';
export type CandleAppearance={style:'solid'|'hollow-up'|'hollow';upColor:string;downColor:string;wickUpColor:string;wickDownColor:string;borderUpColor:string;borderDownColor:string;showWicks:boolean;showBorders:boolean};
const palettes:Partial<Record<'US'|'CN',CandleAppearance>>={};
export function defaultCandleAppearance(market:'US'|'CN'):CandleAppearance{
 const defaults=palettes[market]??=candleSettings<CandleAppearance>('default',market);
 return {...defaults};
}
export function normalizeCandleAppearance(raw:unknown,market:'US'|'CN'):CandleAppearance{
 return candleSettings<CandleAppearance>('normalize',market,raw);
}

type SeriesAppearance = {options:Partial<CandlestickSeriesOptions>;fill:[string,string]};
export function candleStyle(appearance:CandleAppearance){
 return candleSettings<SeriesAppearance>('series',undefined,appearance);
}
