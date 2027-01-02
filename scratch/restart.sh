# `gm hub restart` with a project: how long, and whether requests fail. BIN=folder with gm and gittem
set -u; export R=$(mktemp -d)/r PORT=7497; . "$(dirname "$0")/lib.sh"; mkdir -p $R/home/.local/bin; cp $BIN/gm $BIN/gittem $R/home/.local/bin/
now() { python3 -c 'import time;print(int(time.time()*1000))'; }
lsof -nP -iTCP:$PORT -sTCP:LISTEN >/dev/null 2>&1 && { echo "refused: port $PORT is taken"; exit 9; }; trap 'pkill -f "$R/home/.local/bin/gm hub"' EXIT
mkrepo $R/src/shop; cd $R/src/shop; g gm up --no-install >/dev/null 2>&1; g git add -A; g git commit -qm "chore: gittem"; g git worktree add -q -b feat/tax ../tax; sleep 8
# A second folder: with each one it adds, the hub stops a file-watch stream.
mkrepo $R/src/stock; curl -s -o /dev/null -w "second project: %{http_code}\n" -X POST -H "Authorization: Bearer $(tok)" -H "Content-Type: application/json" -d "{\"path\":\"$R/src/stock\"}" http://127.0.0.1:$PORT/api/projects; sleep 2
pid() { api /hub | python3 -c 'import json,sys; print(json.load(sys.stdin)["pid"])' 2>/dev/null || echo none; }
for i in $(seq ${N:-3}); do
  ( ok=0; bad=0; end=$(( $(now) + 8000 )); while [ $(now) -lt $end ]; do if curl -s -m 100 -o /dev/null -f -H "Authorization: Bearer $(tok)" http://127.0.0.1:$PORT/api/hub; then ok=$((ok+1)); else bad=$((bad+1)); fi; done; echo "   requests meanwhile: $ok ok, $bad failed" ) & Q=$!
  sleep 1; was=$(pid); a=$(now); g gm hub restart --port $PORT; c=$?; b=$(now); wait $Q; echo "restart $i: exit $c, $((b-a)) ms, process $was -> $(pid), projects $(api /hub | python3 -c 'import json,sys; print(len(json.load(sys.stdin)["projects"]))'), hubs $(pgrep -f "$R/home/.local/bin/gm hub --listen" | wc -l | tr -d " ")"; sleep 3
done
echo "gm hub processes: $(pgrep -f "$R/home/.local/bin/gm hub" | wc -l)"; a=$(now); g gm hub stop --port $PORT; g gm up --no-install >/dev/null 2>&1; b=$(now); echo "stop and gm up: $((b-a)) ms"; pkill -f "$R/home/.local/bin/gm hub"; grep -v indexed $R/home/.gittem/hub.log | grep -iE "handing|warn|error|serve" | tail -8
