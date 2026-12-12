import {candleSettings} from './candleSettingsModel';
import type {CandleAppearance} from './candleAppearance';

export type Props = {
  market:'US'|'CN'; onMarket:(market:'US'|'CN')=>void;
  appearance:CandleAppearance; onChange:(patch:Partial<CandleAppearance>)=>void;
  snapCrosshairTime:boolean; onCrosshairSnapChange:(enabled:boolean)=>void;
};
type View = {editing:string;restore:string;forced:boolean;borderNote:string;borders:boolean;wicks:boolean;fill:string[]};

export function mountCandleSettings(root:HTMLElement, initial:Props) {
  let props = initial;
  const template = candleSettings<{html:string;colors:[keyof CandleAppearance,string][]}>('shell');
  root.innerHTML = template.html;
  const get = <T extends Element>(selector:string) => root.querySelector<T>(selector)!;
  const grid = get<HTMLElement>('.candle-color-grid');
  const colors = template.colors.map(([key,text]) => {
    const label = document.createElement('label'), span = document.createElement('span');
    span.textContent = text;
    const picker = document.createElement('input');
    picker.type = 'color';
    picker.dataset.control = key;
    picker.setAttribute('aria-label',text+'颜色');
    label.append(span,picker);
    grid.append(label);
    return {picker,key};
  });
  const input = (key:string) => get<HTMLInputElement>('[data-control="'+key+'"]');
  const preview = Array.from(root.querySelectorAll('svg g'), group => ({
    group,line:group.querySelector('line')!,rect:group.querySelector('rect')!,circle:group.querySelector('circle')!,
  }));
  const labels = root.querySelectorAll<HTMLElement>('.candle-preview span');
  function update(next:Props) {
    props = next;
    const a = next.appearance;
    const view = candleSettings<View>('view',next.market,a);
    for (const tab of root.querySelectorAll<HTMLElement>('[role=tab]')) {
      tab.setAttribute('aria-selected',String(tab.dataset.action===next.market.toLowerCase()));
    }
    get('.candle-editing-market').textContent = view.editing;
    get('.candle-restore').textContent = view.restore;
    input('snap').checked = next.snapCrosshairTime;
    input('showWicks').checked = view.wicks;
    const border = input('showBorders');
    border.checked = view.borders;
    border.disabled = view.forced;
    border.nextSibling!.textContent = '显示边框'+view.borderNote;
    get<HTMLSelectElement>('select').value = a.style;
    for (const {picker,key} of colors) {
      const value=String(a[key]).toLowerCase();
      if (picker.value!==value) picker.value=value;
    }
    preview.forEach(({group,line,rect,circle},i) => {
      const body = i ? a.downColor : a.upColor;
      if (view.wicks && !line.parentNode) group.insertBefore(line,rect);
      if (!view.wicks && line.parentNode) line.remove();
      line.setAttribute('stroke',i ? a.wickDownColor : a.wickUpColor);
      rect.setAttribute('stroke',view.borders ? (i ? a.borderDownColor : a.borderUpColor) : 'none');
      rect.setAttribute('fill',view.fill[i]);
      circle.setAttribute('fill',body);
      labels[i].style.color = body;
    });
  }
  function click(event:MouseEvent) {
    const action = (event.target as Element).closest<HTMLButtonElement>('button')?.dataset.action;
    if (!action) return;
    if (action==='us' || action==='cn') props.onMarket(action==='us'?'US':'CN');
    else props.onChange(candleSettings(action,props.market,props.appearance));
  }
  function change(event:Event) {
    const field = event.target as HTMLInputElement;
    const key = field.dataset.control;
    if (field.type==='color' && props.appearance[key as keyof CandleAppearance]===field.value) return;
    if (key==='snap') props.onCrosshairSnapChange(field.checked);
    else if (key) props.onChange({[key]:field.type==='checkbox' ? field.checked : field.value});
  }
  const previewColor = (event:Event) => { if ((event.target as HTMLInputElement).type==='color') change(event) };
  root.addEventListener('input',previewColor);
  root.addEventListener('click',click);
  root.addEventListener('change',change);
  update(initial);
  return {update,dispose(){root.removeEventListener('input',previewColor);root.removeEventListener('click',click);root.removeEventListener('change',change)}};
}
