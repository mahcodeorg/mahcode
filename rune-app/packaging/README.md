# Packaging inputs

`scripts/rune-app-build.sh` reads these. Icons are not stored here: the script draws every size
from `macos/AppIcon.svg`.

- `android/res/`: the adaptive launcher icon. The script copies it and adds the foreground image.
