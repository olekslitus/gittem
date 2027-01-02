# seeds a v0.1.1 user's state. needs R PORT AWSPORT, lib sourced. OLD=dir with v0.1.1 gm
start_aws() { python3 $REL/aws.py $AWSPORT 2>$R/aws.log & AWSPID=$!; }
export X="AWS_ENDPOINT_URL=http://127.0.0.1:$AWSPORT AWS_ACCESS_KEY_ID=x AWS_SECRET_ACCESS_KEY=y AWS_REGION=us-east-1"
seed() {
mkdir -p $R/home/.local/bin; cp $OLD/gm $OLD/gittem $R/home/.local/bin/
mkrepo $R/src/shop; cd $R/src/shop
g gm up --no-install 2>&1 | tail -3
cat > .gittem/secrets.yaml <<'Y'
# the shop's secrets
stages: [development, production]
default_stage: development
source:
  kind: aws-secrets-manager
  region: us-east-1
agents:
  stages: [development]
  deny: [DB_URL]
Y
cat > .gittem/checks.yaml <<'Y'
version: 1
checks:
  - id: no-print
    description: No print in the shop
    kind: forbid_pattern
    pattern: 'print\('
    paths: "src/**/*.py"
Y
g git add -A; g git commit -qm "chore: gittem settings"
g git init -q --bare -b main $R/src/origin.git; g git remote add origin $R/src/origin.git; g git push -q -u origin main; g git remote set-head origin main
g gm secrets sync
g gm notes add src/shop/cart.py#total -m "Prices are in cents, never floats."
g git add -A; g git commit -qm "docs: a note"; g git push -q
g gm context install claude; g gm context install codex; g gm context install gemini
g git worktree add -q -b feat/tax ../tax; g git worktree add -q -b feat/discount ../discount
sed -i.bak 's/cost += prices\[item\] \* count/cost += round(prices[item] * count * 1.2)/' ../tax/src/shop/cart.py
sed -i.bak 's/cost += prices\[item\] \* count/cost += prices[item] * count * 90 \/\/ 100/' ../discount/src/shop/cart.py
rm -f ../*/src/shop/*.bak
curl -s -X POST -H "Authorization: Bearer $(tok)" -H 'content-type: application/json' -d '{"project":"shop","pr":7,"events":["ci_failed"],"hours":100}' http://127.0.0.1:$PORT/api/watches | head -c 300; echo
g gm tool board '{"action":"add","title":"Add gift cards"}' | head -c 400; echo
sleep 3
}
edit() { hook PostToolUse $R/src/$1 Edit "{\"file_path\":\"$R/src/$1/src/shop/cart.py\"}" $2; echo; }
