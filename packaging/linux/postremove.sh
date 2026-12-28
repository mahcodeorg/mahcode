#!/bin/sh
# Never touches anyone's home directory. Silent on upgrades.
case "${1:-}" in
    upgrade | failed-upgrade | 1) ;;
    *)
        cat <<'MSG'
mahcode is removed. Your chats and settings are kept in ~/.local/share/mahcode
and ~/.config/mahcode. A daemon that is still running stops at logout, or now
with: systemctl --user disable --now mahcode.service
MSG
        ;;
esac
