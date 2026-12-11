import {createContext, useContext, useEffect, useState, type ReactNode} from 'react';
import {Moon, Sun} from 'lucide-react';
import './theme.css';
import './market-table.css';

import {createThemeModel, type Theme} from './themeModel';
import {applyTheme,observeTheme,sharedTheme} from './themeSync';
const ThemeContext = createContext<{
  theme: Theme;
  toggleTheme: () => void;
  ready: boolean;
  saving: boolean;
  error: string;
}>({
  theme: 'dark', toggleTheme: () => {}, ready: false, saving: false, error: '',
});

export function ThemeProvider({children}: {children: ReactNode}) {
  const [model] = useState(() => createThemeModel(document.documentElement.dataset.theme==='light'?'light':'dark'));
  const [{theme, ready, saving, error}, setState] = useState(() => model.state());

  useEffect(()=>applyTheme(theme),[theme]);
  useEffect(()=>observeTheme(model,()=>setState(model.state())),[model]);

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
