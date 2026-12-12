import requirements from '../../app/indicator_inputs.json';
import {workspaceView} from './workspaceModel';
import type {Bar} from './indicators';

type Requirements = {fields: string[]; adjustment?: string; providers?: string[]};
const inputs = requirements as Record<string, Requirements>;

export function inputIssue(bars: Bar[], name: string, params: string) {
  if (!bars.length) return '';
  const spec = Object.hasOwn(inputs, name) ? inputs[name] : undefined;
  const fields = name === 'CUSTOM'
    ? workspaceView<string[]>('indicator_rules', {
        op: 'formula_fields', formula: String(JSON.parse(params).formula ?? ''),
      })
    : spec?.fields ?? [];
  if (!fields.length && !spec?.providers && !spec?.adjustment) return '';

  // Send only distinct metadata and column counts. Preserve Number.isFinite
  // before JSON encoding, which would otherwise conflate NaN, infinity and null.
  const providers = spec?.providers ? new Set<string>() : undefined;
  const adjustments = spec?.adjustment ? new Set<string>() : undefined;
  const missing: [string, number][] = fields.map(field => [field, 0]);
  for (const bar of bars) {
    providers?.add(bar.provider ?? '');
    adjustments?.add(bar.adjustment ?? 'none');
    for (const column of missing) {
      const field = column[0];
      const value = field === 'volume' || field === 'turnover' ? bar[field] : bar.fields?.[field];
      if (!Number.isFinite(value)) column[1]++;
    }
  }
  return workspaceView<string>('indicator_rules', {
    op: 'input_issue', spec: spec ?? {}, missing,
    providers: providers && Array.from(providers),
    adjustments: adjustments && Array.from(adjustments),
  });
}
