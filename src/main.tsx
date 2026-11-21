import ReactDOM from 'react-dom/client';
import { App } from './App';
import { loadSettings, loadSystemInfo } from './settings';
import './styles.css';

// Read settings and the Windows language before rendering, so the UI doesn't show one language and then switch
Promise.all([loadSettings(), loadSystemInfo()]).then(([settings, sys]) => {
  const r = document.documentElement;
  if (settings.theme !== 'system') r.setAttribute('data-theme', settings.theme);
  ReactDOM.createRoot(document.getElementById('root')!).render(<App initialSettings={settings} sys={sys} />);
});
