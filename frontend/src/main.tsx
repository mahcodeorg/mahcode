import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import { WindowsTitleBar } from './components/shell/WindowsTitleBar';
import '@fontsource-variable/geist';
import '@fontsource-variable/geist-mono';
import './index.css';
import { installDropGuard } from './lib/dropGuard';
import { installKeyboardViewport } from './lib/keyboardViewport';
import { installScrollGuard } from './lib/scrollGuard';
import { applyAppSettings, getAppSettings } from './store/appSettings';

installDropGuard();
installScrollGuard();
installKeyboardViewport();
applyAppSettings(getAppSettings());

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <WindowsTitleBar />
    <App />
  </StrictMode>,
);
