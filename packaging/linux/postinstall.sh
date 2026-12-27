#!/bin/sh
# Runs as root. mahcode is a per-user service, so nothing is started or enabled.
cat <<'MSG'
mahcode is installed. Each user starts it for themselves: open Mahcode from the
application menu, or run `mahcode server start`. After an upgrade, run
`mahcode server restart` (it interrupts running chats).
An earlier install.sh or source install in your home directory keeps being used
by its service until you remove it:
https://github.com/mahcodeorg/mahcode/blob/main/docs/guides/installation.md
MSG
