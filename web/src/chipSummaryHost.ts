import {browserInstance} from './browserModel';

type Engine = {
  memory: WebAssembly.Memory;
  chip_init(us: boolean): void;
  chip_action(action: number): number;
  chip_length(which: number): number;
  chip_output(which: number): number;
  chip_input(length: number): number;
  chip_error(ticket: number): boolean;
  chip_page(ticket: number, total: number, hasRows: boolean): boolean;
  chip_row(symbolBytes: number, profitBytes: number): void;
  chip_finish(hasRows: boolean): void;
};
type Row = {symbol: string; profit_ratio: number | null; interval_overlap: number | null};
const percent = (value: number | null) =>
  typeof value === 'number' && Number.isFinite(value) ? (value * 100).toFixed(2) + '%' : '—';

export function mountChipSummary(details: HTMLDetailsElement, market: 'CN' | 'US') {
  const core = browserInstance() as unknown as Engine;
  const encoder = new TextEncoder(), decoder = new TextDecoder();
  const output = (which: number) => decoder.decode(
    new Uint8Array(core.memory.buffer, core.chip_output(which), core.chip_length(which)));
  function write(...fields: string[]) {
    const parts = fields.map(text => encoder.encode(text));
    const size = parts.reduce((sum, part) => sum + part.length, 0);
    const ptr = core.chip_input(size);
    const memory = new Uint8Array(core.memory.buffer, ptr, size);
    let offset = 0;
    for (const part of parts) { memory.set(part, offset); offset += part.length; }
    return parts.map(part => part.length);
  }

  core.chip_init(market === 'US');
  const summary = document.createElement('summary');
  summary.textContent = output(2);
  details.replaceChildren(summary);
  function render() {
    while (summary.nextSibling) summary.nextSibling.remove();
    summary.insertAdjacentHTML('afterend', output(0));
  }
  render();

  let current: AbortController | undefined;
  async function act(action: number) {
    const ticket = core.chip_action(action);
    if (!ticket && action !== 0) return;
    current?.abort();
    if (!ticket) return;
    current = new AbortController();
    const {signal} = current;
    render();
    try {
      const response = await fetch(output(1), {signal});
      const data = await response.json();
      if (signal.aborted) return;
      if (!response.ok) throw Error(data.detail || '读取筹码快照失败');
      const rows: Row[] = data.rows;
      write(data.provider ?? '');
      if (!core.chip_page(ticket, data.total, rows.length > 0)) return;
      for (const row of rows) {
        const [symbol, profit] = write(row.symbol, percent(row.profit_ratio), percent(row.interval_overlap));
        core.chip_row(symbol, profit);
      }
      core.chip_finish(rows.length > 0);
      render();
    } catch (error) {
      if (signal.aborted) return;
      write(String((error as Error)?.message || error));
      if (core.chip_error(ticket)) render();
    }
  }
  const toggle = () => { void act(details.open ? 1 : 0); };
  const click = (event: MouseEvent) => {
    const button = (event.target as Element).closest<HTMLButtonElement>('button[data-chip]');
    if (button && !button.disabled) void act(Number(button.dataset.chip));
  };
  details.addEventListener('toggle', toggle);
  details.addEventListener('click', click);
  if (details.open) toggle();
  return () => {
    details.removeEventListener('toggle', toggle);
    details.removeEventListener('click', click);
    current?.abort();
    core.chip_action(0);
  };
}
