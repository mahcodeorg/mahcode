# Web pictures for L2 (same invented data as `demo/l2/`)

> The web app was removed after tag `v1.12.0`: run these steps in a checkout of that tag.

Same setup as `demo/l1/web/WEB.md`, using port **4141** (never 4040) and `.tmp/l2/` in the worktree:

1. Build frontend into `.tmp/l2/web-dist` (link `node_modules` from main checkout, remove link afterwards).
2. Start throwaway daemon on port 4141 with `MAHCODE_DATA_DIR=.tmp/l2/web-data`.
3. Fill: `sh rune-app/demo/l2/web/fill.sh 4141 .tmp/l2/web-token.txt .tmp/l2/greenhouse`
4. Preview & shoot: `node rune-app/demo/l2/web/shot-web.cjs .tmp/l2 .tmp/l2`
5. Pair side by side with `magick web-X.png app-X.png -resize x900 -background gray +append side-X.png`.
