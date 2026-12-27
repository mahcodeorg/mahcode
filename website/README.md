# mahcode Promotional Website

Standalone Vite + React + TypeScript promotional site for `mahcode`, including the App Store End User License Agreement (`/eula`) and Privacy Policy (`/privacy`).

## Scripts

```bash
npm install
npm run dev       # Vite dev server
npm run build     # Type-check (tsc -b) + production bundle in dist/
npm run preview   # Preview dist/ locally
npm run lint      # Type-check only
npm test          # Unit tests (Node 22.6 or later)
```

## Download links

The page offers only files that are in the latest GitHub release. It reads `/api/latest-release`,
which the site's nginx (`deploy/nginx.conf`) fetches from GitHub and caches for 10 minutes. If
GitHub can't be reached, the last good answer is served; with none, the Mac button opens the
release page, Windows shows the WSL steps and Linux only the install command. A new release needs no
rebuild or redeploy.

To see the site against a saved answer (dev server only, nothing of this is in the build):

```bash
RELEASE_FIXTURE=1.9.0 npm run dev         # setup file, DMG and Linux packages
RELEASE_FIXTURE=1.9.0-some-packages npm run dev  # only some Linux packages
RELEASE_FIXTURE=1.9.0-no-dmg npm run dev  # no DMG yet
RELEASE_FIXTURE=1.8.0 npm run dev         # no Windows files
RELEASE_FIXTURE=malformed npm run dev     # a broken answer
RELEASE_FIXTURE=failed npm run dev        # GitHub unreachable
```

The answers are in `test/fixtures/`. `failed` is any name without a file there.

## Legal Placeholders (EULA & Privacy)

Before publishing to App Store Connect or production hosting, fill in the single configuration constant in `src/content/legalConfig.ts` (`LEGAL_CONFIG`):

- `developerLegalName`
- `contactEmail`
- `developerAddress`
- `governingLawJurisdiction`
- `effectiveDate`

Both `/eula` and `/privacy` render directly from `LEGAL_CONFIG`.

## Hosting & Deep Links

The site uses `BrowserRouter` for clean `/`, `/eula`, and `/privacy` URLs. Vite's `appType: 'spa'` handles fallback routing in `dev` and `preview`. When deploying `dist/` to a static host (Nginx, Caddy, Cloudflare Pages, S3/CloudFront), configure a catch-all rewrite to `/index.html` so direct visits to `/eula` and `/privacy` resolve to the SPA.
