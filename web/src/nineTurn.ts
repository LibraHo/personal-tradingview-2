import {nineCounts} from './indicatorMath';
import type {Bar} from './indicators';

export {nineLabels as nineTurnLabels} from './indicatorMath';

export function nineTurnCounts(bars: Pick<Bar, 'close'>[]) {
  return nineCounts(bars.map(bar => bar.close));
}
