export XDG_STATE_HOME=$PWD/state HOME=$PWD/state/home
for th in dark light; do
 for spec in "wide 1200x800 none" "phone 390x800 none" "popover 1200x800 click.json" "hover 1200x800 hover.json"; do
  set -- $spec
  if [ "$3" = none ]; then S=""; else S="--rune-script $3"; fi
  timeout 90 mahcode-app --fixtures .. --snap app-$1-$th.png --settle --size $2 --theme $th $S </dev/null >/dev/null 2>&1
 done; done
