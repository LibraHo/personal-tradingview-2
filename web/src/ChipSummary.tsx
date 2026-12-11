import {useLayoutEffect, useRef} from 'react';
import {mountChipSummary} from './chipSummaryHost';

export default function ChipSummary({market}: {market: 'CN' | 'US'}) {
  const root = useRef<HTMLDetailsElement>(null);
  useLayoutEffect(() => mountChipSummary(root.current!, market), [market]);
  return <details ref={root}/>;
}
