import type {Bar} from './indicators';
import {sixPulseRows} from './sixpulse';
import {sixPriceForecast} from './indicatorMath';

export type SixPulsePriceLevel = {
  price: number;
  red: boolean;
  names: string[];
  emphasis: string[];
};

export function prepareSixPulsePrice(bars:Bar[],p:Record<string,number>){
  return bars.length<2?null:sixPriceForecast(bars,p,sixPulseRows);
}

/** Nearest opposite-colour price for each row, plus the six-red/three-green boundaries. */
export function sixPulsePriceLevels(bars: Bar[], p: Record<string, number>, tick: number,
  targets: readonly (readonly [boolean, number, string])[] = [[true, 6, '六红'], [false, 3, '三绿']]): SixPulsePriceLevel[] {
  const prepared = prepareSixPulsePrice(bars, p);
  if (!prepared || !Number.isFinite(tick) || tick <= 0) return [];
  return prepared.levels(tick,targets);
}
