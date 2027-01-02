#!/bin/sh
set -eu

# Install mahcode (server and desktop app) from GitHub Releases, start the
# server in the background and open the app. Without a desktop session only the
# server is installed.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/mahcodeorg/mahcode/main/scripts/install.sh | sh
#
# Optional environment variables:
#   MAHCODE_VERSION      Specific version to install (e.g. 1.1.0 or v1.1.0); default: latest
#   MAHCODE_INSTALL_DIR  Destination directory for the binary; default: $HOME/.local/bin
#   MAHCODE_NO_SERVICE   1: only install the binary
#   MAHCODE_NO_APP       1: no desktop app, server only
#   MAHCODE_NO_OPEN      1: do not open the app
#   PORT                 Port of a new installation; default: 4040
#
# An installation that this script did not make (built from source, another
# service definition, custom settings) is never changed.
#
# Everything is inside functions and `main` is called on the last line, so a
# download that is cut off half way runs nothing.

REPO="mahcodeorg/mahcode"
WORK=""

say() { printf '%s\n' "$*"; }
die() {
    printf 'error: %s\n' "$*" >&2
    exit 1
}

need_cmd() {
    command -v "$1" >/dev/null 2>&1 || die "required command '$1' not found"
}

cleanup() {
    if [ -n "$WORK" ]; then
        rm -rf "$WORK"
    fi
}

detect_platform() {
    OS="$(uname -s)"
    ARCH="$(uname -m)"
    case "$ARCH" in
        x86_64 | amd64) ARCH="x86_64" ;;
        aarch64 | arm64) ARCH="aarch64" ;;
        *) die "unsupported architecture '$ARCH'" ;;
    esac
    case "$OS:$ARCH" in
        Darwin:aarch64) TARGET="aarch64-apple-darwin" ;;
        Linux:x86_64) TARGET="x86_64-unknown-linux-gnu" ;;
        Linux:aarch64) TARGET="aarch64-unknown-linux-gnu" ;;
        *) die "unsupported platform '$OS/$ARCH' (supported: macOS arm64, Linux x86_64/arm64)" ;;
    esac
}

sha256_of() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{ print $1 }'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | awk '{ print $1 }'
    else
        die "neither sha256sum nor shasum found to verify download"
    fi
}

# The path with its directory resolved, so two spellings compare equal.
canonical() {
    if [ -d "$(dirname "$1")" ]; then
        printf '%s/%s\n' "$(cd -P "$(dirname "$1")" && pwd -P)" "$(basename "$1")"
    else
        printf '%s\n' "$1"
    fi
}

# Value of KEY in daemon.env (empty when unset).
env_value() {
    [ -f "$ENV_FILE" ] || return 0
    val="$(sed -n "s/^[[:space:]]*\(export[[:space:]][[:space:]]*\)\{0,1\}$1[[:space:]]*=[[:space:]]*//p" "$ENV_FILE" |
        tail -n 1 | tr -d '\r')"
    val="$(printf '%s' "$val" | sed 's/[[:space:]]*$//')"
    case "$val" in
        \"*\")
            val="${val#\"}"
            val="${val%\"}"
            ;;
        \'*\')
            val="${val#\'}"
            val="${val%\'}"
            ;;
    esac
    printf '%s\n' "$val"
}

# Argument following a flag (--port, --host) in the service definition.
definition_value() {
    [ -f "$DEFINITION" ] || return 0
    if [ "$OS" = "Darwin" ]; then
        sed -n "/<string>$1<\/string>/{n;s/.*<string>\(.*\)<\/string>.*/\1/p;}" "$DEFINITION" | head -n 1
    else
        sed -n "s/^ExecStart=.* $1 \([^ ]*\).*/\1/p" "$DEFINITION" | tail -n 1 | tr -d '"'
    fi
}

# Where the server is, or will be: the service's own arguments, else
# daemon.env, else (for a new install) this shell.
find_address() {
    PORT_NOW="$(definition_value --port)"
    [ -n "$PORT_NOW" ] || PORT_NOW="$(env_value PORT)"
    PORT_NOW="${PORT_NOW:-${PORT:-4040}}"
    HOST_NOW="$(definition_value --host)"
    [ -n "$HOST_NOW" ] || HOST_NOW="$(env_value HOST)"
    if [ -z "$HOST_NOW" ]; then
        # Shells often export HOST as the computer's name; only an address counts.
        case "${HOST:-}" in
            localhost | *:* | [0-9]*.[0-9]*.[0-9]*.[0-9]*) HOST_NOW="$HOST" ;;
        esac
    fi
    case "$HOST_NOW" in
        "" | 0.0.0.0 | localhost) HOST_NOW="127.0.0.1" ;;
        ::) HOST_NOW="[::1]" ;;
        *:*) HOST_NOW="[$HOST_NOW]" ;;
    esac
    URL="http://$HOST_NOW:$PORT_NOW"
}

# Binary named by the installed service definition.
service_binary() {
    if [ "$OS" = "Darwin" ]; then
        sed -n '/<key>ProgramArguments<\/key>/,/<\/array>/s/.*<string>\(.*\)<\/string>.*/\1/p' \
            "$DEFINITION" | head -n 1
    else
        line="$(sed -n 's/^ExecStart=//p' "$DEFINITION" | tail -n 1)"
        case "$line" in
            \"*)
                line="${line#\"}"
                printf '%s\n' "${line%%\"*}"
                ;;
            *) printf '%s\n' "${line%% *}" ;;
        esac
    fi
}

# Does the installed service run the binary this script manages?
service_runs_our_binary() {
    unit_bin="$(service_binary)"
    [ -n "$unit_bin" ] || return 1
    [ "$(canonical "$unit_bin")" = "$(canonical "$BIN")" ] && return 0
    # macOS runs a copy inside an app bundle that records its source's checksum.
    case "$unit_bin" in
        *"/mahcode Agent.app/"*)
            info="${unit_bin%/MacOS/*}/Info.plist"
            [ -f "$BIN" ] && [ -f "$info" ] && grep -q "$(sha256_of "$BIN")" "$info"
            ;;
        *) return 1 ;;
    esac
}

# A mahcode that this script did not install (empty when there is none).
foreign_binary() {
    for candidate in "$HOME/.cargo/bin/mahcode" "$(command -v mahcode 2>/dev/null || true)"; do
        case "$candidate" in
            /*) ;;
            *) continue ;;
        esac
        [ -x "$candidate" ] || continue
        [ "$(canonical "$candidate")" = "$(canonical "$BIN")" ] && continue
        printf '%s\n' "$candidate"
        return 0
    done
}

leave_alone() {
    say ""
    say "mahcode is already set up on this computer, and not by this installer:"
    say "  $1"
    say ""
    say "Nothing was changed. Your settings, service and binary are as they were."
    say "  Built from source:  git pull && ./deploy.sh   (in your mahcode checkout)"
    say "  Linux package:      update it with your package manager"
    say "  Status:             mahcode server status"
    say "  Address:            $URL"
    say "To put a second copy in $INSTALL_DIR without touching that setup:"
    say "  curl -fsSL https://raw.githubusercontent.com/$REPO/main/scripts/install.sh | MAHCODE_NO_SERVICE=1 sh"
    exit 1
}

# Look at what is already here, before anything is downloaded or written.
survey() {
    ENV_FILE="$HOME/.config/mahcode/daemon.env"
    if [ "$OS" = "Darwin" ]; then
        DEFINITION="$HOME/Library/LaunchAgents/dev.mahcode.daemon.plist"
    else
        DEFINITION="$HOME/.config/systemd/user/mahcode.service"
    fi
    find_address

    if [ -L "$BIN" ]; then
        leave_alone "$BIN is a link to $(readlink "$BIN")"
    fi

    SERVICE_IS_OURS=0
    FOREIGN="$(foreign_binary)"
    [ "${MAHCODE_NO_SERVICE:-0}" = "1" ] && return 0
    if [ -f "$DEFINITION" ]; then
        service_runs_our_binary ||
            leave_alone "the service in $DEFINITION runs $(service_binary)"
        SERVICE_IS_OURS=1
    elif [ -n "$FOREIGN" ] && [ ! -e "$BIN" ]; then
        leave_alone "$FOREIGN"
    fi
}

# The desktop app this script installed earlier: its executable is recorded with
# its checksum, so a copy that was rebuilt or replaced since is no longer ours.
recorded_app() {
    [ -f "$APP_MARK" ] || return 1
    path="$(sed -n 's/^path=//p' "$APP_MARK")"
    [ -n "$path" ] && [ -f "$path" ] || return 1
    [ "$(sed -n 's/^sha256=//p' "$APP_MARK")" = "$(sha256_of "$path")" ] || return 1
    printf '%s\n' "$path"
}

# A desktop app installed some other way (TestFlight, the DMG, a Linux package,
# a source build).
other_app() {
    ours="$(recorded_app || true)"
    if [ "$OS" = "Darwin" ]; then
        for candidate in /Applications/mahcode.app "$HOME/Applications/mahcode.app"; do
            [ -d "$candidate" ] || continue
            case "$ours" in "$candidate"/*) continue ;; esac
            printf '%s\n' "$candidate"
            return 0
        done
    else
        for candidate in "$INSTALL_DIR/mahcode-gui" "$HOME/.local/bin/mahcode-gui" \
            "$HOME/.cargo/bin/mahcode-gui" "$(command -v mahcode-gui 2>/dev/null || true)"; do
            case "$candidate" in /*) ;; *) continue ;; esac
            [ -x "$candidate" ] || continue
            [ -n "$ours" ] && [ "$(canonical "$candidate")" = "$(canonical "$ours")" ] && continue
            printf '%s\n' "$candidate"
            return 0
        done
    fi
}

# How an app that someone else installed gets updated.
other_app_update() {
    if [ "$OS" = "Darwin" ]; then
        say "Update it the way you installed it: TestFlight, or the newest DMG from"
        say "https://github.com/$REPO/releases/latest (added some time after each release)."
    else
        say "Update it the way you installed it (your package manager, or your source checkout)."
    fi
}

# The libraries the Linux app cannot open a window without that are not
# installed (empty when all are, or when this cannot be told).
missing_libraries() {
    libraries=""
    for tool in ldconfig /sbin/ldconfig /usr/sbin/ldconfig; do
        libraries="$("$tool" -p 2>/dev/null)" || libraries=""
        [ -z "$libraries" ] || break
    done
    [ -n "$libraries" ] || return 0
    if [ -n "${WAYLAND_DISPLAY:-}" ]; then
        needed="libwayland-client.so.0 libxkbcommon.so.0"
    else
        needed="libxcb.so.1 libxkbcommon.so.0 libxkbcommon-x11.so.0"
    fi
    for name in $needed; do
        case "$libraries" in
            *"$name "*) ;;
            *) printf '%s ' "$name" ;;
        esac
    done
}

# The command that installs those libraries on this distribution. Never run here.
libraries_hint() {
    ids=""
    if [ -r /etc/os-release ]; then
        ids="$(sed -n 's/^ID=//p;s/^ID_LIKE=//p' /etc/os-release | tr -d "\"'" | tr '\n' ' ')"
    fi
    case " $ids " in
        *" debian "* | *" ubuntu "*) say "sudo apt install libwayland-client0 libxkbcommon0 libxkbcommon-x11-0 libxcb1 libx11-6 libfontconfig1 libvulkan1" ;;
        *" fedora "* | *" rhel "*) say "sudo dnf install libwayland-client libxkbcommon libxkbcommon-x11 libxcb libX11 fontconfig vulkan-loader" ;;
        *" arch "*) say "sudo pacman -S wayland libxkbcommon libxkbcommon-x11 libxcb libx11 fontconfig vulkan-icd-loader" ;;
        *suse*) say "sudo zypper install libwayland-client0 libxkbcommon0 libxkbcommon-x11-0 libxcb1 libX11-6 fontconfig libvulkan1" ;;
        *) say "install the Wayland, X11 (xcb), xkbcommon and xkbcommon-x11 libraries of your distribution" ;;
    esac
}

# Decide whether this run installs the app, before anything is downloaded.
plan_app() {
    APP_MARK="$HOME/.local/share/mahcode/app-install"
    WANT_APP=0
    APP_OPEN=""
    APP_NOTE=""
    [ "${MAHCODE_NO_SERVICE:-0}" != "1" ] || return 0
    [ "${MAHCODE_NO_APP:-0}" != "1" ] || return 0
    [ -z "$FOREIGN" ] || return 0
    [ "$(id -u)" != "0" ] || return 0
    other="$(other_app)"
    if [ -n "$other" ]; then
        APP_OPEN="$other"
        APP_NOTE="The desktop app at $other was not installed by this script, so it was left as it is.
$(other_app_update)"
        return 0
    fi
    if [ "$OS" = "Linux" ]; then
        # An app installed earlier is updated from any session.
        if ! has_desktop && [ -z "$(recorded_app || true)" ]; then
            APP_NOTE="No desktop session here, so the desktop app was not installed."
            return 0
        fi
        missing="$(missing_libraries)"
        if has_desktop && [ -n "$missing" ]; then
            APP_NOTE="The desktop app was not installed or updated: these libraries are missing: $missing
Install them and run this installer again:
  $(libraries_hint)"
            if grep -q '^version=1\.' "$APP_MARK" 2>/dev/null && recorded_app >/dev/null; then
                APP_NOTE="$APP_NOTE
Until then the old app does not work with this server."
            fi
            return 0
        fi
    fi
    WANT_APP=1
}

listed_sha() {
    awk -v f="$1" '$2 == f || $2 == ("./" f) { print $1; exit }' "${WORK}/SHA256SUMS"
}

fetch_verified() {
    say "==> Downloading $1 (${TAG})"
    curl -fsSL "${BASE_URL}/$1" -o "${WORK}/$1" || die "download of $1 failed"
    expected="$(listed_sha "$1")"
    [ -n "$expected" ] || die "checksum for $1 not found in SHA256SUMS"
    actual="$(sha256_of "${WORK}/$1")"
    [ "$expected" = "$actual" ] || die "checksum mismatch for $1 (expected ${expected}, got ${actual})"
    say "==> Checksum verified (${actual})"
}

# Download the app and check it can be installed. Sets APP_SRC on success.
fetch_app() {
    APP_SRC=""
    [ "$WANT_APP" = "1" ] || return 0
    if [ "$OS" = "Darwin" ]; then
        app_asset="mahcode-app-${VER}-${TARGET}.zip"
    else
        app_asset="mahcode-gui-${VER}-${TARGET}.tar.gz"
    fi
    if [ -z "$(listed_sha "$app_asset")" ]; then
        APP_NOTE="Release ${TAG} has no desktop app."
        return 0
    fi
    fetch_verified "$app_asset"
    mkdir "$WORK/app"
    if [ "$OS" = "Darwin" ]; then
        ditto -x -k "$WORK/$app_asset" "$WORK/app"
        codesign --verify --strict "$WORK/app/mahcode.app" ||
            die "the downloaded app failed its signature check"
        APP_SRC="$WORK/app/mahcode.app"
        return 0
    fi
    tar -xzf "$WORK/$app_asset" -C "$WORK/app"
    gui="$WORK/app/mahcode-gui-${VER}-${TARGET}/mahcode-gui"
    [ -f "$gui" ] || die "app not found in ${app_asset}"
    if "$gui" --version >/dev/null 2>&1; then
        APP_SRC="${gui%/*}"
    else
        APP_NOTE="The desktop app does not run on this system, so only the server was installed."
    fi
}

download_and_install() {
    if [ -n "${MAHCODE_VERSION:-}" ]; then
        TAG="v${MAHCODE_VERSION#v}"
        API_URL="https://api.github.com/repos/${REPO}/releases/tags/${TAG}"
    else
        API_URL="https://api.github.com/repos/${REPO}/releases/latest"
    fi

    RELEASE_JSON="$(curl -fsSL -H "Accept: application/vnd.github+json" "$API_URL")" ||
        die "could not reach $API_URL"
    TAG="$(printf '%s\n' "$RELEASE_JSON" | sed -n 's/.*"tag_name":[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
    [ -n "$TAG" ] || die "could not determine release tag from $API_URL"
    VER="${TAG#v}"
    ASSET="mahcode-${VER}-${TARGET}.tar.gz"
    BASE_URL="https://github.com/${REPO}/releases/download/${TAG}"

    curl -fsSL "${BASE_URL}/SHA256SUMS" -o "${WORK}/SHA256SUMS" || die "download of SHA256SUMS failed"
    [ -n "$(listed_sha "$ASSET")" ] || die "checksum for ${ASSET} not found in SHA256SUMS"
    fetch_verified "$ASSET"
    # The app is fetched before anything is replaced, so both move together.
    fetch_app

    tar -xzf "${WORK}/${ASSET}" -C "$WORK"
    BIN_SRC="${WORK}/mahcode-${VER}-${TARGET}/mahcode"
    [ -f "$BIN_SRC" ] || die "binary not found in archive at ${BIN_SRC}"

    if ! mkdir -p "$INSTALL_DIR" 2>/dev/null || [ ! -w "$INSTALL_DIR" ]; then
        die "cannot write to '$INSTALL_DIR' (set MAHCODE_INSTALL_DIR to a writable directory)"
    fi

    # Copy next to the target and rename, so the binary is replaced whole.
    STAGED="${INSTALL_DIR}/.mahcode.new.$$"
    cp "$BIN_SRC" "$STAGED"
    chmod 0755 "$STAGED"
    if ! VERSION_LINE="$("$STAGED" --version 2>&1)"; then
        rm -f "$STAGED"
        die "the downloaded binary does not run on this system: $VERSION_LINE"
    fi
    mv -f "$STAGED" "$BIN"
    say "==> Installed ${VERSION_LINE} to ${BIN}"
}

desktop_escape_exec() {
    printf '%s' "$1" | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g' -e 's/`/\\`/g' -e 's/\$/\\$/g' -e 's/%/%%/g'
}

install_macos_app() {
    apps="/Applications"
    previous="$(recorded_app || true)"
    if [ -n "$previous" ]; then
        apps="${previous%/mahcode.app/*}"
    elif [ ! -w "$apps" ]; then
        apps="$HOME/Applications"
    fi
    mkdir -p "$apps"
    APP_OPEN="$apps/mahcode.app"
    rm -rf "$apps/.mahcode.app.new" "$apps/.mahcode.app.old"
    ditto "$APP_SRC" "$apps/.mahcode.app.new"
    if [ -d "$APP_OPEN" ]; then
        mv "$APP_OPEN" "$apps/.mahcode.app.old"
        if ! mv "$apps/.mahcode.app.new" "$APP_OPEN"; then
            mv "$apps/.mahcode.app.old" "$APP_OPEN" 2>/dev/null || true
            die "failed to move updated app into place at $APP_OPEN"
        fi
    else
        mv "$apps/.mahcode.app.new" "$APP_OPEN"
    fi
    rm -rf "$apps/.mahcode.app.old"
    # Releases up to 1.12 named the program `mahcode`.
    app_exe="$APP_OPEN/Contents/MacOS/mahcode-app"
    [ -f "$app_exe" ] || app_exe="$APP_OPEN/Contents/MacOS/mahcode"
}

install_linux_app() {
    data="${XDG_DATA_HOME:-$HOME/.local/share}"
    APP_OPEN="$INSTALL_DIR/mahcode-gui"
    app_exe="$APP_OPEN"
    cp "$APP_SRC/mahcode-gui" "$INSTALL_DIR/.mahcode-gui.new.$$"
    chmod 0755 "$INSTALL_DIR/.mahcode-gui.new.$$"
    mv -f "$INSTALL_DIR/.mahcode-gui.new.$$" "$APP_OPEN"
    mkdir -p "$data/applications" "$data/icons/hicolor/256x256/apps"
    cp "$APP_SRC/mahcode.png" "$data/icons/hicolor/256x256/apps/mahcode.png"
    {
        say "[Desktop Entry]"
        say "Version=1.0"
        say "Name=Mahcode"
        say "Comment=mahcode desktop app"
        say "Exec=\"$(desktop_escape_exec "$APP_OPEN")\""
        say "Terminal=false"
        say "Type=Application"
        say "Categories=Development;"
        say "Icon=mahcode"
        say "StartupNotify=true"
        say "StartupWMClass=dev.mahcode.app"
    } >"$data/applications/Mahcode.desktop"
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$data/applications" >/dev/null 2>&1 || true
    fi
}

install_app() {
    [ -n "$APP_SRC" ] || return 0
    if [ "$OS" = "Darwin" ]; then
        install_macos_app
    else
        install_linux_app
    fi
    mkdir -p "${APP_MARK%/*}"
    printf 'path=%s\nsha256=%s\nversion=%s\n' "$app_exe" "$(sha256_of "$app_exe")" "$VER" >"$APP_MARK"
    say "==> Installed the desktop app to ${APP_OPEN}"
}

# "free", "mahcode" (a daemon answers) or "other" (something else listens).
port_state() {
    rc=0
    body="$(curl -s --noproxy '*' --max-time 3 "$URL/api/health" 2>/dev/null)" || rc=$?
    if [ "$rc" = "7" ]; then
        say free
        return 0
    fi
    case "$body" in
        *'"status":"ok"'*'"version"'*) say mahcode ;;
        *) say other ;;
    esac
}

has_desktop() {
    [ -z "${SSH_CONNECTION:-}${SSH_TTY:-}" ] || return 1
    [ "$OS" = "Darwin" ] || [ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ]
}

# By itself the app looks for a server on 127.0.0.1:4040 only.
app_finds_server() {
    [ "$URL" = "http://127.0.0.1:4040" ]
}

# Open the desktop app. Only called once the server has answered its health
# check.
open_ui() {
    [ "${MAHCODE_NO_OPEN:-0}" = "1" ] && return 0
    has_desktop || return 0
    [ -n "$APP_OPEN" ] || return 0
    if [ "$OS" = "Darwin" ]; then
        app_finds_server || return 0
        open "$APP_OPEN" </dev/null >/dev/null 2>&1 || true
    elif app_finds_server; then
        "$APP_OPEN" </dev/null >/dev/null 2>&1 &
    else
        MAHCODE_URL="$URL" "$APP_OPEN" </dev/null >/dev/null 2>&1 &
    fi
}

app_address_hint() {
    [ -n "$APP_OPEN" ] && ! app_finds_server || return 0
    say ""
    say "The desktop app finds a server on port 4040 by itself. For this one, add"
    say "$URL in the app as a server."
}

path_hint() {
    case ":${PATH}:" in
        *":${INSTALL_DIR}:"*)
            CMD="mahcode"
            return 0
            ;;
    esac
    CMD="$BIN"
    say ""
    say "${INSTALL_DIR} is not in your PATH. To type just 'mahcode', run this once and open a new terminal:"
    case "$(basename "${SHELL:-sh}")" in
        fish) say "  fish_add_path \"${INSTALL_DIR}\"" ;;
        zsh) say "  echo 'export PATH=\"${INSTALL_DIR}:\$PATH\"' >> ~/.zshrc" ;;
        bash)
            if [ "$OS" = "Darwin" ]; then
                say "  echo 'export PATH=\"${INSTALL_DIR}:\$PATH\"' >> ~/.bash_profile"
            else
                say "  echo 'export PATH=\"${INSTALL_DIR}:\$PATH\"' >> ~/.bashrc"
            fi
            ;;
        *) say "  echo 'export PATH=\"${INSTALL_DIR}:\$PATH\"' >> ~/.profile" ;;
    esac
}

update_hint() {
    # Releases before `mahcode update` are updated by running this script again.
    if "$BIN" update --help </dev/null >/dev/null 2>&1; then
        say "$CMD update"
    else
        say "run this installer again"
    fi
}

start_by_hand() {
    serve="$CMD serve"
    [ "$PORT_NOW" = "4040" ] || serve="$serve --port $PORT_NOW"
    say ""
    say "mahcode is installed, but not running in the background: $1"
    say "Start it by hand:"
    say "  $serve"
    say "It then answers at $URL"
}

running_summary() {
    say ""
    say "mahcode is running in the background and starts again when you log in."
    say ""
    say "  Server:  $URL"
    [ -z "$APP_OPEN" ] || say "  App:     $APP_OPEN"
    say "  Stop:    $CMD server stop"
    say "  Update:  $(update_hint)"
    say "  Remove:  $CMD server uninstall && rm \"$BIN\""
    say "           (app and data: https://github.com/$REPO/blob/main/docs/guides/installation.md#uninstall)"
    app_address_hint
    if [ "$OS" = "Linux" ] && ! has_desktop; then
        say ""
        say "To keep it running after you log out:  loginctl enable-linger $(id -un)"
    fi
}

# A service that already runs our binary: the new file is in place, and the
# definition and settings stay exactly as the user has them.
existing_service() {
    if [ "$OS" = "Darwin" ]; then
        restart="$CMD server restart"
        # The service runs a copy in an app bundle. Rebuild it from the new
        # binary now (nothing restarts), so both stay recognisably the same.
        case "$(service_binary)" in
            *"/mahcode Agent.app/"*)
                "$BIN" server refresh-bundle </dev/null >/dev/null 2>&1 || true
                ;;
        esac
    else
        restart="systemctl --user restart mahcode.service"
    fi
    say ""
    say "Your mahcode service was left as it is."
    case "$(port_state)" in
        mahcode)
            running="$(curl -s --noproxy '*' --max-time 3 "$URL/api/health" 2>/dev/null |
                sed -n 's/.*"version":[[:space:]]*"\([^"]*\)".*/\1/p' || true)"
            if [ "$running" != "$VER" ]; then
                say "It is still running version $running. Restart it when no chat is busy:"
                say "  $restart"
            fi
            say "Address: $URL"
            app_address_hint
            open_ui
            ;;
        *)
            say "It is not running. Start it with:"
            say "  $restart"
            say "It then answers at $URL"
            ;;
    esac
}

setup_service() {
    if [ "$SERVICE_IS_OURS" = "1" ]; then
        existing_service
        return 0
    fi
    if [ -n "$FOREIGN" ]; then
        say ""
        say "Another mahcode is installed at $FOREIGN, so no background service was set up."
        say "Address: $URL"
        return 0
    fi
    if [ "$(id -u)" = "0" ]; then
        start_by_hand "you are root, and the service belongs to a normal user."
        return 0
    fi
    if [ "$OS" = "Linux" ] &&
        ! { command -v systemctl >/dev/null 2>&1 && systemctl --user show-environment >/dev/null 2>&1; }; then
        start_by_hand "there is no systemd user session here (container, WSL without systemd, or su)."
        return 0
    fi
    case "$(port_state)" in
        mahcode)
            say ""
            say "A mahcode server that you started yourself already answers on port $PORT_NOW."
            say "It was left running, and no background service was set up."
            say "Address: $URL"
            app_address_hint
            open_ui
            return 0
            ;;
        other)
            say ""
            say "Port $PORT_NOW is already used by another program, so mahcode was not started."
            say "Free the port and run the installer again, or pick another port:"
            say "  PORT=4050 $CMD server install && $CMD server start"
            say "It then answers at http://127.0.0.1:4050"
            return 0
            ;;
    esac

    say "==> Starting the background service"
    # An existing daemon.env (kept by `server uninstall`, or written by hand)
    # wins over this shell's variables and keeps its exact text.
    kept=""
    if [ -f "$ENV_FILE" ]; then
        kept="$WORK/daemon.env"
        cp "$ENV_FILE" "$kept"
    fi
    started=1
    (
        if [ -n "$kept" ]; then
            unset PORT HOST MAHCODE_ALLOWED_ORIGINS MAHCODE_DATA_DIR \
                MAHCODE_API_TOKEN_FILE MAHCODE_TRUSTED_PROXIES
        fi
        # Not the local.env of whatever directory this runs in.
        export MAHCODE_LOCAL_ENV=/dev/null
        # `server start` returns once the health check answers.
        "$BIN" server install --binary "$BIN" && "$BIN" server start
    ) </dev/null >"$WORK/service.log" 2>&1 || started=0
    if [ -n "$kept" ] && ! cmp -s "$kept" "$ENV_FILE"; then
        cp "$kept" "$ENV_FILE"
    fi
    if [ "$started" = "0" ]; then
        sed 's/^/    /' "$WORK/service.log"
        start_by_hand "the service did not start (see above; '$CMD server logs' has more)."
        return 0
    fi
    running_summary
    open_ui
}

main() {
    need_cmd curl
    need_cmd tar
    need_cmd uname
    [ -n "${HOME:-}" ] || die "HOME is not set"

    detect_platform
    INSTALL_DIR="${MAHCODE_INSTALL_DIR:-$HOME/.local/bin}"
    case "$INSTALL_DIR" in
        /*) ;;
        *) INSTALL_DIR="$(pwd)/$INSTALL_DIR" ;;
    esac
    BIN="${INSTALL_DIR}/mahcode"

    survey
    plan_app

    WORK="$(mktemp -d)"
    trap cleanup EXIT
    trap 'exit 130' INT TERM

    download_and_install
    install_app
    path_hint
    if [ -n "$APP_NOTE" ]; then
        say ""
        say "$APP_NOTE"
    fi

    if [ "${MAHCODE_NO_SERVICE:-0}" = "1" ]; then
        return 0
    fi
    setup_service
}

main "$@"
