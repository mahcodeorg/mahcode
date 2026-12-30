#!/bin/sh
# Fills a throwaway daemon with the same invented data as `demo/l2/`.
#   usage: fill.sh <port> <token-file> <project-dir>
set -eu
PORT=${1:?port}; TOKEN=$(cat "${2:?token file}"); DIR=${3:?project dir}
API=http://127.0.0.1:$PORT/api
req() { curl -fsS -X "$1" -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' "$API/$2" -d "$3"; }
PID=$(req POST projects "{\"name\":\"greenhouse\",\"path\":\"$DIR\"}" | sed -n 's/.*"id":"\([^"]*\)".*/\1/p' | head -1)
req POST "projects/$PID/bots" '{"name":"Gardener","description":"Looks after plants","icon":"avatar:201"}' >/dev/null
req POST "projects/$PID/bots" '{"name":"Waterer","icon":"avatar:216"}' >/dev/null
S1=$(req POST "sessions" "{\"project_id\":\"$PID\",\"agent\":\"build\",\"title\":\"Watering schedule\"}" | sed -n 's/.*"id":"\([^"]*\)".*/\1/p' | head -1)
req PATCH "sessions/$S1" '{"pinned":true}' >/dev/null
req POST "sessions" "{\"project_id\":\"$PID\",\"agent\":\"build\",\"title\":\"Soil pH check\"}" >/dev/null
echo "project $PID filled (pinned $S1)"
