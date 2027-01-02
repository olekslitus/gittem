# NEW=folder with the packaged 0.2.0 archive; the real v0.1.1 is downloaded
set -u; HERE=$(cd "$(dirname "$0")" && pwd); ROOT=$(mktemp -d); export TMPDIR=${TMPDIR:-/tmp}; T=$(uname -m)-unknown-linux-gnu; S=$HERE/../scripts/install.sh
say() { echo; echo "=== $*"; }
mkdir -p $ROOT/rel/download/v0.2.0 $ROOT/rel/download/v0.1.1; cp $NEW/* $ROOT/rel/download/v0.2.0/
for f in gittem-0.1.1-$T.tar.gz gittem-0.1.1-$T.tar.gz.sha256; do curl -fsSL -o $ROOT/rel/download/v0.1.1/$f https://github.com/olekslitus/gittem/releases/download/v0.1.1/$f; done
python3 $HERE/srv.py $ROOT/rel 7488 0.2.0 & SRV=$!; sleep 1
ins() { env -i HOME=$R/home PATH=/usr/bin:/bin TMPDIR=$TMPDIR GITTEM_RELEASES=http://127.0.0.1:7488 "$@" sh $S; echo "exit $?"; }
edit() { hook PostToolUse $R/src/$1 Edit "{\"file_path\":\"$R/src/$1/src/shop/cart.py\"}" $2; echo; }
overlap() { edit $1 $2 | grep -o "changes the same lines[^.]*" || echo "no overlap told"; }
state() { api /hub | python3 -c 'import json,sys; d=json.load(sys.stdin); print(d.get("version"), [p["id"] for p in d["projects"]])'; api '/watches?project=shop' | grep -o '"id":"w-[^"]*"'; g gm tool board '{"action":"list"}' | grep title; g gm notes list; g gm run -- sh -c 'echo "maps=$MAPS_KEY"'; g gm check 2>&1 | tail -2; }

say "FRESH: install, pinned, missing, bad checksum"; export R=$ROOT/fresh PORT=7493; . $HERE/lib.sh
ins; g gm --version; ins GITTEM_VERSION=0.1.1 GITTEM_INSTALL_DIR=$R/o | tail -1; $R/o/gm --version; ins GITTEM_VERSION=9.9.9 | tail -2
mkdir -p $ROOT/rel/download/v0.2.1; for f in $NEW/*; do cp $f $ROOT/rel/download/v0.2.1/$(basename $f | sed s/0.2.0/0.2.1/); done; sed -i 's/^./x/' $ROOT/rel/download/v0.2.1/*.sha256; ins GITTEM_VERSION=0.2.1 GITTEM_INSTALL_DIR=$R/bad | tail -2; ls $R/bad 2>&1
say "first use"; mkrepo $R/src/shop; cd $R/src/shop; g gm up --no-install; g git status --short; for a in claude codex gemini; do g gm context install $a; done; g git add -A; g git commit -qm "chore: gittem"
g gm worktree new feat/tax --help >/dev/null; g git worktree add -q -b feat/tax ../tax; g git worktree add -q -b feat/discount ../discount; hook SessionStart $R/src/tax "" '{}' s1 | head -c 300; echo
sed -i 's/cost += prices\[item\] \* count/cost += round(prices[item] * count * 1.2)/' ../tax/src/shop/cart.py; sed -i 's/cost += prices\[item\] \* count/cost += prices[item] * count * 90 \/\/ 100/' ../discount/src/shop/cart.py
for i in 1 2 3 4; do sleep 6; echo "$((i*6)) s: tax: $(overlap tax s1); discount: $(overlap discount s2)"; done
curl -s -o /dev/null -w "GUI %{http_code}\n" http://127.0.0.1:$PORT/; for a in $(curl -s http://127.0.0.1:$PORT/ | grep -oE '/assets/[^"]+\.(js|css)'); do curl -s -o /dev/null -w "%{http_code} %{size_download} $a\n" http://127.0.0.1:$PORT$a; done
H1=$(pgrep -f "$R/home/.local/bin/gm hub"); ins | tail -1; ps -p $H1 -o pid=,args= | cut -c1-60
say "gm down"; g gm worktree new keep-me 2>&1 | head -1; echo draft > ../shop.worktrees/keep-me/draft.txt; g gm worktree new drop-me 2>&1 | head -1; echo work > ../shop.worktrees/drop-me/work.txt; g gm worktree rm drop-me --force 2>&1 | tail -1; g gm down; echo "exit $?"; g git status --short; echo "hubs left: $(pgrep -fc "$R/home/.local/bin/gm hub")"; ls -A $R/home/.gittem | tr '\n' ' '; echo
echo "-- --purge --yes, with uncommitted work in the trash"; g gm down --purge --yes; echo "exit $?"; ls -d $R/home/.gittem; T=$(g gm worktree restore 2>&1 | grep -o 'drop-me-[0-9]*' | head -1); g gm worktree restore $T 2>&1 | tail -1; cat ../shop.worktrees/drop-me/work.txt; rm ../shop.worktrees/drop-me/work.txt; g gm worktree rm drop-me 2>&1 | tail -1
echo "-- --purge --yes, with nothing of that"; g gm down --purge --yes; echo "exit $?"; ls -A $R/home; ls ../shop.worktrees; cat ../shop.worktrees/keep-me/draft.txt

say "UPGRADE from the real 0.1.1, by docs/guide/install.md"; export R=$ROOT/up PORT=7494 AWSPORT=7484; . $HERE/lib.sh; . $HERE/seed.sh; mkdir -p $R/old; tar -xzf $ROOT/rel/download/v0.1.1/gittem-0.1.1-$T.tar.gz -C $R/old --strip-components 1; OLD=$R/old
start_aws; seed > $R/seed.log 2>&1; tail -2 $R/seed.log; cd $R/src/shop; state; H1=$(pgrep -f "$R/home/.local/bin/gm hub")
ins | tail -2; echo "-- new gm, old hub: $(g gm --version)"; ps -p $H1 -o pid= ; overlap tax s1; state
echo "-- gm hub restart"; g gm hub restart --port $PORT; echo "exit $?"; echo "-- gm hub stop"; g gm hub stop --port $PORT; echo "exit $?"; echo "-- gm up"; g gm up --no-install 2>&1 | head -5; g gm hub status --port $PORT; state; for a in claude codex gemini; do g gm context install $a; done; sleep 16; overlap tax s3; overlap discount s4
say "back to 0.1.1"; ins GITTEM_VERSION=0.1.1 | tail -1; pkill -f "$R/home/.local/bin/gm hub"; sleep 2; g gm up --no-install 2>&1 | head -4; state; grep -iE "warn|error" $R/home/.gittem/hub.log | tail -3
say "forward again"; pkill -f "$R/home/.local/bin/gm hub"; sleep 1; ins | tail -1; g gm up --no-install 2>/dev/null | sed -n 3p; state; pkill -f "$R/home/.local/bin/gm hub"

say "RESTART with two projects"; N=5 BIN=$R/home/.local/bin bash $HERE/restart.sh
say "gm hub install (systemd)"; export XDG_RUNTIME_DIR=/run/user/$(id -u); sudo loginctl enable-linger $(id -un); sleep 2; if systemctl --user is-system-running; [ -S $XDG_RUNTIME_DIR/systemd/private ]; then
  (cd $R/src/shop; export GITTEM_SECRETS_KEYSTORE=file; G=$R/home/.local/bin/gm; $G hub install --repo $R/src/shop; $G hub status; $G hub restart; $G hub status; systemctl --user show gittem-hub -p MainPID -p NRestarts -p ActiveState; $G hub stop; $G hub status; $G hub uninstall; ls ~/.config/systemd/user); else echo "no user systemd here"; fi
say "OTHER SYSTEMS refuse and keep what is there"; for im in alpine:3.22 ubuntu:20.04 debian:12 fedora:43; do echo "-- $im"; docker run --rm --network host -v $HERE/..:/w:ro $im sh -c '(apk add -q curl || { apt-get update -qq; apt-get install -y -qq curl; } || true) >/dev/null 2>&1; mkdir -p ~/.local/bin; echo old > ~/.local/bin/gm; GITTEM_RELEASES=http://127.0.0.1:7488 sh /w/scripts/install.sh; echo "exit $?"; head -c 3 ~/.local/bin/gm | tr -cd "a-z"; echo; ~/.local/bin/gm --version 2>&1 | head -1' 2>&1 | tail -7; done
kill $SRV $AWSPID; true
