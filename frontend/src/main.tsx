import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import './index.css';
import { installDropGuard } from './lib/dropGuard';
import { applyAppSettings, getAppSettings } from './store/appSettings';

installDropGuard();
applyAppSettings(getAppSettings());

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
