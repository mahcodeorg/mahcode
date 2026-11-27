# mahcode Promotional Website

Standalone Vite + React + TypeScript promotional site for `mahcode`, including the App Store End User License Agreement (`/eula`) and Privacy Policy (`/privacy`).

## Scripts

```bash
npm install
npm run dev       # Vite dev server
npm run build     # Type-check (tsc -b) + production bundle in dist/
npm run preview   # Preview dist/ locally
npm run lint      # Type-check only
```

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
