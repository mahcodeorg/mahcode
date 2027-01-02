# Web pictures for L4a (same invented data as `demo/l4a/`)

> The web app was removed after tag `v1.12.0`: run these steps in a checkout of that tag.

Same setup as `demo/l1/web/WEB.md`, using port **4141** (never 4040) and `.tmp/l4a/` in the worktree:

1. Build frontend into `.tmp/l4a/web-dist` (link `node_modules` from main checkout, remove link afterwards).
2. Start throwaway daemon on port 4141 with `MAHCODE_DATA_DIR=.tmp/l4a/web-data`.
3. Fill: `sh rune-app/demo/l4a/web/fill.sh 4141 .tmp/l4a/web-token.txt .tmp/l4a/greenhouse`
4. Preview & shoot: `node rune-app/demo/l4a/web/shot-web.cjs .tmp/l4a .tmp/l4a`
5. Pair side by side with `magick web-X.png app-X.png -resize x900 -background gray +append side-X.png`.
