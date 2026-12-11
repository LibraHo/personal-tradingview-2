import type {RadarItem} from './MarketRadar';

export type Stock = RadarItem & {price:number|null;streak:number|null;reopen_count:number|null;industry:string|null;
  first_seal:number|null;last_seal:number|null;sealed_funds:number|null;
  turnover_amount:number|null;turnover_pct:number|null;float_market_cap:number|null;
  seal_to_turnover_pct:number|null;seal_to_float_pct:number|null};
