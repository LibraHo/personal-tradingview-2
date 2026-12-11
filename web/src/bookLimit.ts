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

export function bookLimit(book: TradingBook | null, symbol: string, selection: LimitSelection, now: number) {
  const unavailable = (message: string) => ({price: '', message});
  if (!book || book.symbol !== symbol) return unavailable('等待读取盘口');
  if (!book.active) return unavailable('休市或交易时段未确认');
  const fresh = (stamp: number) => Number.isFinite(stamp) && stamp <= now + 2 && now - stamp <= 6;
  if (!fresh(book.read_at)) return unavailable('盘口读取已过期');
  const {source, rank} = selection;
  if ((source !== 'sell' && book.bid_at != null && !fresh(book.bid_at)) ||
      (source !== 'buy' && book.ask_at != null && !fresh(book.ask_at))) return unavailable('所选盘口报价已过期');
  const sidePrices = (side: 'buy' | 'sell') => [...new Set(book.levels
    .filter(row => row.side === side && Number.isFinite(row.price) && row.price > 0 && row.qty > 0)
    .map(row => row.price))].sort((a, b) => side === 'buy' ? b - a : a - b);
  const bids = sidePrices('buy'), asks = sidePrices('sell');
  let raw: number;
  if (source === 'mid') {
    if (!bids.length || !asks.length) return unavailable('中间价需要买一和卖一报价');
    if (bids[0] > asks[0]) return unavailable('买一高于卖一，等待盘口更新');
    raw = (bids[0] + asks[0]) / 2;
  } else {
    raw = (source === 'buy' ? bids : asks)[rank - 1];
    if (!raw) return unavailable('所选档位暂无报价');
  }
  const scale = raw >= 1 ? 100 : 10000;
  const rounded = Math.round((raw + Number.EPSILON * raw) * scale) / scale;
  if (rounded <= 0) return unavailable('报价低于最小可用价格');
  return {price: rounded.toFixed(rounded >= 1 ? 2 : 4), message: ''};
}
