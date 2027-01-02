# source me: R=root of the test, PORT
R=${R:?}; PORT=${PORT:?}
REL=$(cd "$(dirname "$BASH_SOURCE")" && pwd)
mkdir -p $R/home $R/src
g() { env -i HOME=$R/home PATH=$R/home/.local/bin:/usr/bin:/bin:/usr/sbin:/sbin TMPDIR=${TMPDIR:-/tmp} LANG=en_US.UTF-8 USER=tester GITTEM_HUB=http://127.0.0.1:$PORT GITTEM_SECRETS_KEYSTORE=file GITTEM_OFFLINE=1 GIT_CONFIG_NOSYSTEM=1 GIT_AUTHOR_NAME=T GIT_AUTHOR_EMAIL=t@example.com GIT_COMMITTER_NAME=T GIT_COMMITTER_EMAIL=t@example.com ${X:-} "$@"; }
tok() { cat $R/home/.gittem/hub.token; }
api() { curl -s -H "Authorization: Bearer $(tok)" "http://127.0.0.1:$PORT/api$1"; }
# hook EVENT DIR TOOL JSON-INPUT [session]
hook() { python3 - "$1" "$2" "$3" "$4" "${5:-s1}" <<'P' | (cd $2 && g gm context hook)
import json,sys
ev,cwd,tool,inp,s=sys.argv[1:]
d={"session_id":s,"cwd":cwd,"hook_event_name":ev,"transcript_path":"/dev/null"}
if tool: d.update(tool_name=tool,tool_input=json.loads(inp),tool_response={})
print(json.dumps(d))
P
}
mkrepo() { # DIR
  mkdir -p $1/src/shop && ( cd $1 && g git init -q -b main . && cat > src/shop/cart.py <<'P'
"""The cart."""


def add(items, item, count=1):
    """Put an item in the cart."""
    items[item] = items.get(item, 0) + count
    return items


def total(items, prices):
    """What the cart costs."""
    cost = 0
    for item, count in items.items():
        cost += prices[item] * count
    return cost
P
  cat > src/shop/order.py <<'P'
"""Orders."""

from shop.cart import total


def place(items, prices):
    """Place an order."""
    return {"total": total(items, prices), "items": items}
P
  touch src/shop/__init__.py; mkdir tests; cat > tests/test_cart.py <<'P'
from shop.cart import add, total


def test_total():
    assert total(add({}, "tea", 2), {"tea": 3}) == 6
P
  printf '[project]\nname = "shop"\nversion = "0.1.0"\n' > pyproject.toml
  g git add -A && g git commit -qm "feat: start" ); }
