#!/bin/sh
# Fills a throwaway daemon with the same invented data as `demo/l4a/`.
#   usage: fill.sh <port> <token-file> <project-dir>
set -eu
PORT=${1:?port}; TOKEN=$(cat "${2:?token file}"); DIR=${3:?project dir}
API=http://127.0.0.1:$PORT/api
req() { curl -fsS -X "$1" -H "Authorization: Bearer $TOKEN" -H 'Content-Type: application/json' "$API/$2" -d "$3"; }
get() { curl -fsS -H "Authorization: Bearer $TOKEN" "$API/$1"; }

PID=$(get projects | DIR="$DIR" node -e "const d=JSON.parse(require('fs').readFileSync(0,'utf8'));const a=Array.isArray(d)?d:d.projects||[];const p=a.find(x=>x.path===process.env.DIR||x.name==='greenhouse');console.log(p?p.id:'')")
if [ -z "$PID" ]; then
  PID=$(req POST projects "{\"name\":\"greenhouse\",\"path\":\"$DIR\"}" | node -e "const d=JSON.parse(require('fs').readFileSync(0,'utf8'));console.log(d.id||d.project?.id)")
fi
WID=$(get "projects/$PID/workspaces" | node -e "const d=JSON.parse(require('fs').readFileSync(0,'utf8'));const a=Array.isArray(d)?d:d.workspaces;console.log(a[0].id)")
BS1=$(req POST "projects/$PID/bots" '{"name":"Gardener","description":"Looks after plants","icon":"avatar:201"}' | node -e "const d=JSON.parse(require('fs').readFileSync(0,'utf8'));console.log(d.session_id||d.bot?.session_id)")
BS2=$(req POST "projects/$PID/bots" '{"name":"Waterer","icon":"avatar:216"}' | node -e "const d=JSON.parse(require('fs').readFileSync(0,'utf8'));console.log(d.session_id||d.bot?.session_id)")
S1=$(req POST "sessions" "{\"project_id\":\"$PID\",\"workspace_id\":\"$WID\",\"agent\":\"build\",\"title\":\"Watering schedule\"}" | node -e "const d=JSON.parse(require('fs').readFileSync(0,'utf8'));console.log(d.id||d.session?.id)")

REV=$(get ui-state | node -e "const d=JSON.parse(require('fs').readFileSync(0,'utf8'));console.log(d.revision??0)")
req PUT ui-state "{\"base_revision\":$REV,\"patch\":{\"active_workspace_id\":\"$WID\",\"pinned_tabs\":[{\"id\":\"pin:session:$BS1\",\"kind\":\"session\",\"ref\":\"$BS1\",\"title\":\"Gardener\",\"workspace_id\":\"$WID\",\"project_id\":\"$PID\"},{\"id\":\"pin:session:$S1\",\"kind\":\"session\",\"ref\":\"$S1\",\"title\":\"Watering schedule\",\"workspace_id\":\"$WID\",\"project_id\":\"$PID\"},{\"id\":\"pin:memories:memories\",\"kind\":\"memories\",\"ref\":\"memories\",\"title\":\"Memories\"},{\"id\":\"pin:automations:automations\",\"kind\":\"automations\",\"ref\":\"automations\",\"title\":\"Automations\"}]}}" >/dev/null

LREV=$(get "workspaces/$WID/layout" | node -e "const d=JSON.parse(require('fs').readFileSync(0,'utf8'));console.log(d.revision??0)")
req PUT "workspaces/$WID/layout" "{\"base_revision\":$LREV,\"layout\":{\"tabs\":{\"t-preview\":{\"id\":\"t-preview\",\"kind\":\"session\",\"ref\":\"$BS2\",\"pinned\":false,\"created_at\":1700000000000},\"t-unk\":{\"id\":\"t-unk\",\"kind\":\"diff\",\"ref\":\"src/main.rs\",\"title\":\"src/main.rs\",\"pinned\":false,\"created_at\":1700000000001}},\"groups\":{\"group-1\":{\"id\":\"group-1\",\"tab_ids\":[\"t-preview\",\"t-unk\"],\"active_tab_id\":\"t-preview\",\"mru\":[\"t-preview\",\"t-unk\"]}},\"root\":{\"type\":\"leaf\",\"group_id\":\"group-1\"},\"active_group_id\":\"group-1\"}}" >/dev/null

echo "project $PID ws $WID filled (bs1=$BS1 bs2=$BS2 s1=$S1)"
