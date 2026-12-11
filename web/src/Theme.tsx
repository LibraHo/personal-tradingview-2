import {createContext, useContext, useEffect, useState, type ReactNode} from 'react';
import {Moon, Sun} from 'lucide-react';
import './theme.css';
import './market-table.css';

import {createThemeModel, type Theme} from './themeModel';
const storageKey = 'nas-market-theme';
const endpoint = location.pathname.startsWith('/trade') ? '/api/market/settings/theme' : '/api/settings/theme';
const ThemeContext = createContext<{
  theme: Theme;
  toggleTheme: () => void;
  ready: boolean;
  saving: boolean;
  error: string;
}>({
  theme: 'dark', toggleTheme: () => {}, ready: false, saving: false, error: '',
});

function readTheme(): Theme {
  try {
    return localStorage.getItem(storageKey) === 'light' ? 'light' : 'dark';
  } catch {
    return 'dark';
  }
}

async function sharedTheme(body?: {value: Theme; initialize?: boolean}): Promise<{value: Theme | null}> {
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

const initialTheme = readTheme();
document.documentElement.dataset.theme = initialTheme;

export function ThemeProvider({children}: {children: ReactNode}) {
  const [model] = useState(() => createThemeModel(initialTheme));
  const [{theme, ready, saving, error}, setState] = useState(() => model.state());

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    try {
      localStorage.setItem(storageKey, theme);
    } catch {
      // The shared setting still works when the browser cache is unavailable.
    }
  }, [theme]);

  useEffect(() => {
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
      if (active) setState(model.state());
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
  }, [model]);

  async function toggleTheme() {
    const next = model.write();
    if (!next) return;
    setState(model.state());
    try {
      const shared = await sharedTheme({value: next});
      model.finishWrite(shared.value);
    } catch {
      model.finishWrite('error');
    }
    setState(model.state());
  }

  return <ThemeContext.Provider value={{theme, toggleTheme, ready, saving, error}}>
    {children}
  </ThemeContext.Provider>;
}

export function useTheme() {
  return useContext(ThemeContext).theme;
}

export function ThemeToggle() {
  const {theme, toggleTheme, ready, saving, error} = useContext(ThemeContext);
  const light = theme === 'light';
  const label = light ? '切换到夜间主题' : '切换到白天主题';
  return <>
    <button type="button" className="theme-toggle" aria-label={label}
      title={saving ? '正在保存主题' : label} disabled={!ready || saving}
      aria-busy={saving} onClick={() => void toggleTheme()}>
      {light ? <Moon size={16} aria-hidden="true"/> : <Sun size={16} aria-hidden="true"/>}
    </button>
    {error && <span className="theme-sync-error" role="alert">{error}</span>}
  </>;
}
