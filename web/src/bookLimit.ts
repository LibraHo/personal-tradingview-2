import {browserInstance} from './browserModel';

export type LimitSource = 'manual' | 'mid' | 'buy' | 'sell';
export type LimitSelection = {source: LimitSource; rank: number};
export const manualLimit: LimitSelection = {source: 'manual', rank: 1};

export type TradingBook = {
  symbol: string;
  active: boolean;
  read_at: number;
  levels: {side: 'buy' | 'sell'; price: number; qty: number}[];
  bid_at?: number | null;
  ask_at?: number | null;
};

type BookEngine = {
  book_begin(same: boolean, active: boolean, readAt: number, now: number, source: number,
             hasBid: boolean, bid: number, hasAsk: boolean, ask: number): number;
  book_level(side: number, price: number, qty: number): void;
  book_price(source: number, rank: number): number;
};
const sources = {manual: 0, mid: 1, buy: 2, sell: 3};
const messages = ['', '等待读取盘口', '休市或交易时段未确认', '盘口读取已过期', '所选盘口报价已过期',
  '中间价需要买一和卖一报价', '买一高于卖一，等待盘口更新', '所选档位暂无报价', '报价低于最小可用价格'];
const numeric = (value: unknown) => typeof value === 'number' ? value : NaN;
let engine: BookEngine;

export function bookLimit(book: TradingBook | null, symbol: string, selection: LimitSelection, now: number) {
  engine ??= browserInstance() as unknown as BookEngine;
  const source = sources[selection.source];
  const error = engine.book_begin(!!book && book.symbol === symbol, !!book?.active, numeric(book?.read_at), now, source,
    book?.bid_at != null, numeric(book?.bid_at), book?.ask_at != null, numeric(book?.ask_at));
  if (error || !book) return {price: '', message: messages[error]};
  for (const row of book.levels) {
    engine.book_level(sources[row.side], numeric(row.price), row.qty);
  }
  const price = engine.book_price(source, selection.rank);
  if (price < 0) return {price: '', message: messages[-price]};
  return {price: price.toFixed(price >= 1 ? 2 : 4), message: ''};
}
