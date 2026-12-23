import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '@fontsource/bricolage-grotesque/500.css';
import '@fontsource/bricolage-grotesque/600.css';
import '@fontsource/bricolage-grotesque/700.css';
import '@fontsource/bricolage-grotesque/800.css';
import '@fontsource/ibm-plex-sans/400.css';
import '@fontsource/ibm-plex-sans/500.css';
import '@fontsource/ibm-plex-sans/600.css';
import '@fontsource/jetbrains-mono/400.css';
import '@fontsource/jetbrains-mono/500.css';
import '@fontsource/jetbrains-mono/600.css';
import './styles/tokens.css';
import './styles/base.css';
import './styles/layout.css';
import './styles/footprint.css';
import './styles/legal.css';
import './styles/pages.css';
import './styles/infographics.css';
import './styles/components.css';
import './styles/topology.css';
import './styles/mocks/shared.css';
import './styles/mocks/automations.css';
import './styles/mocks/mcp.css';
import './styles/mocks/phone.css';
import './styles/bots.css';
import './styles/bots-workspace.css';
import './styles/bots-components.css';
import './styles/bots-extras.css';
import { App } from './App';

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
