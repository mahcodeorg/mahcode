# Web pictures for L1 (same invented data as `demo/l1/`)

> The web app was removed after tag `v1.12.0`: run these steps in a checkout of that tag.

Run from the repository root; `L` is a scratch folder (here `.tmp/l1`, git-ignored). Nothing
touches the live daemon: port **4141**, own data dir, own HOME, never 4040.

1. Build this branch's frontend (link `node_modules` from your main checkout, remove the link
   afterwards):

       ln -sfn <main checkout>/frontend/node_modules frontend/node_modules
       (cd frontend && npx vite build --outDir $L/web-dist --emptyOutDir)

2. Scratch project folder (a git repo on `main` with one commit, so the status bar shows `main`
   and no real branch name), token, and the daemon started *from that folder*. Unset the three
   variables that point at the live daemon:

       mkdir -p $L/home $L/greenhouse && (cd $L/greenhouse && git init -q -b main && git commit -q --allow-empty -m init)
       openssl rand -base64 48 | tr -d '/+=\n' > $L/web-token.txt
       cd $L/greenhouse && env -u MAHCODE_API_TOKEN_FILE -u MAHCODE_ALLOWED_ORIGINS -u MAHCODE_SESSION_ID \
         HOME=$L/home MAHCODE_DATA_DIR=$L/web-data XDG_CONFIG_HOME=$L/home/.config XDG_STATE_HOME=$L/home/state \
         XDG_CACHE_HOME=$L/home/.cache MAHCODE_API_TOKEN=$(cat $L/web-token.txt) \
         mahcode serve --port 4141 --host 127.0.0.1 &

3. Fill it (project `greenhouse`, bots Gardener and Waterer):

       sh rune-app/demo/l1/web/fill.sh 4141 $L/web-token.txt $L/greenhouse

4. Serve the build with the `/api` proxy and take the pictures (headless Chrome, port 9334; the
   script sets the server name "Local", the token and the theme in `localStorage`):

       (cd frontend && VITE_DEV_PROXY_TARGET=http://127.0.0.1:4141 npx vite preview --outDir $L/web-dist --port 5174 --host 127.0.0.1 &)
       node rune-app/demo/l1/web/shot-web.cjs $L $L        # web-{wide,phone,drawer}-{dark,light}.png

5. Stop the preview and the daemon, delete the `node_modules` link.

The app side is `demo/README.md` (`demo/l1/`). Put the pairs side by side with
`magick web-X.png app-X.png -resize x900 -background gray +append side-X.png`.

Known and expected differences at this stage: the web shows its tab bar and review panel
(L4), a status bar with branch and version (L3 content), and, in the drawer footer, the
add-project and sidebar-options buttons.
