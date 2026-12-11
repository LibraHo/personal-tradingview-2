import {createThemeModel,type Theme} from './themeModel';
const storageKey = 'nas-market-theme';
const endpoint = location.pathname.startsWith('/trade') ? '/api/market/settings/theme' : '/api/settings/theme';
function readTheme(): Theme {
  try {
    return localStorage.getItem(storageKey) === 'light' ? 'light' : 'dark';
  } catch {
    return 'dark';
  }
}

export async function sharedTheme(body?: {value: Theme; initialize?: boolean}): Promise<{value: Theme | null}> {
  const response = await fetch(endpoint, {
    method: body ? 'PUT' : 'GET',
    cache: 'no-store',
    signal: AbortSignal.timeout(10000),
    headers: body ? {'Content-Type': 'application/json'} : undefined,
    body: body ? JSON.stringify(body) : undefined,
  });
  const data = await response.json();
  if (!response.ok || !['dark', 'light', null].includes(data.value)) {
    throw new Error('主题设置暂不可用');
  }
  return data;
}

export const initialTheme = readTheme();
document.documentElement.dataset.theme = initialTheme;

export function applyTheme(theme:Theme){
 document.documentElement.dataset.theme=theme;
 try{localStorage.setItem(storageKey,theme)}catch{/* Read-only browser storage. */}
}

export function observeTheme(model:ReturnType<typeof createThemeModel>,changed:()=>void){
    let active = true;
    async function refresh() {
      const ticket = model.read(document.hidden);
      if (!ticket) return;
      try {
        let shared = await sharedTheme();
        if (active && shared.value === null) {
          shared = await sharedTheme({value: initialTheme, initialize: true});
        }
        model.finishRead(ticket, shared.value);
      } catch {
        model.finishRead(ticket, 'error');
      }
      if (active) changed();
    }
    void refresh();
    const timer = window.setInterval(() => void refresh(), 5000);
    const onFocus = () => void refresh();
    window.addEventListener('focus', onFocus);
    document.addEventListener('visibilitychange', onFocus);
    return () => {
      active = false;
      model.cancelRead();
      window.clearInterval(timer);
      window.removeEventListener('focus', onFocus);
      document.removeEventListener('visibilitychange', onFocus);
    };
}
