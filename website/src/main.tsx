import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '@fontsource/bricolage-grotesque/600.css';
import '@fontsource/bricolage-grotesque/700.css';
import '@fontsource/ibm-plex-sans/400.css';
import '@fontsource/ibm-plex-sans/600.css';
import '@fontsource/jetbrains-mono/400.css';
import './styles/base.css';
import './styles/site.css';
import './styles/download.css';
import './styles/bots.css';
import './styles/legal.css';
import { App } from './App';
import { loadRelease } from './lib/latestRelease';

// The release answer is usually here at once. Waiting a moment for it means the
// download buttons don't change under the visitor; a slow one doesn't hold the page.
const shortWait = new Promise((resolve) => setTimeout(resolve, 500));

void Promise.race([loadRelease(), shortWait]).then(() => {
  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
});
