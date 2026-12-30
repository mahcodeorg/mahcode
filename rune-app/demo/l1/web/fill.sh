#!/bin/sh
# Fills a throwaway daemon with the same invented data as `demo/l1/` (see WEB.md).
#   usage: fill.sh <port> <token-file> <project-dir>
# The project dir must exist (an empty `git init` folder is enough).
set -eu
PORT=${1:?port}; TOKEN=$(cat "${2:?token file}"); DIR=${3:?project dir}
API=http://127.0.0.1:$PORT/api
post() { curl -fsS -X POST -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' "$API/$1" -d "$2"; }
PID=$(post projects "{\"name\":\"greenhouse\",\"path\":\"$DIR\"}" | sed -n 's/.*"id":"\([^"]*\)".*/\1/p' | head -1)
post "projects/$PID/bots" '{"name":"Gardener","description":"Looks after plants","icon":"avatar:201"}' >/dev/null
post "projects/$PID/bots" '{"name":"Waterer","icon":"avatar:216"}' >/dev/null
echo "project $PID filled"
