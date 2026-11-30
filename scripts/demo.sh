#!/usr/bin/env bash
# Testnet demo: one approval by the owner, two valid payouts, one over-cap
# payout that is rejected. Testnet only. Keys live in the CLI keystore, not here.
set -euo pipefail
export PATH=/opt/homebrew/bin:$PATH   # a newer stellar CLI than ~/.cargo/bin may be needed

N=testnet
CODE=tNGN
UNIT=10000000   # stroops per unit, shown for readability. Real decimals are read from the token below.
EXPLORER=https://stellar.expert/explorer/testnet/tx

log() { printf '\n== %s\n' "$*"; }
# Invoke a contract fn as <source>, logging output (it includes the tx hash).
# pipefail makes this return the contract call's exit status.
invoke() { local id=$1 src=$2; shift 2
  stellar contract invoke --id "$id" --source "$src" --network $N -- "$@" 2>&1 | tee -a demo-output.log; }

cd "$(dirname "$0")/.."
: > demo-output.log

log "Build contract"
stellar contract build >/dev/null

log "Create and fund testnet accounts (Friendbot, no real money)"
for k in issuer owner agent alice bob; do
  stellar keys generate "sp-$k" --network $N --fund --overwrite >/dev/null 2>&1
done
addr() { stellar keys address "sp-$1"; }
ISSUER=$(addr issuer); OWNER=$(addr owner); AGENT=$(addr agent)
ALICE=$(addr alice); BOB=$(addr bob)
ASSET="$CODE:$ISSUER"
echo "asset  $ASSET (testnet stand-in, not a real naira asset)"

log "Trustlines for owner, alice, bob"
for k in owner alice bob; do
  stellar tx new change-trust --source "sp-$k" --line "$ASSET" --network $N >/dev/null
done

log "Issue 1000 $CODE to owner"
stellar tx new payment --source sp-issuer --destination "$OWNER" \
  --asset "$ASSET" --amount $((1000 * UNIT)) --network $N >/dev/null

log "Deploy the asset contract and the mandate contract"
TOKEN=$(stellar contract asset deploy --asset "$ASSET" --source sp-issuer --network $N 2>/dev/null \
  || stellar contract id asset --asset "$ASSET" --network $N)
MANDATE=$(stellar contract deploy \
  --wasm target/wasm32v1-none/release/mandate.wasm --source sp-owner --network $N 2>/dev/null | tail -1)
echo "token   $TOKEN"
echo "mandate $MANDATE"

log "Token decimals, read from the token"
DEC=$(stellar contract invoke --id "$TOKEN" --source sp-owner --network $N -- decimals 2>/dev/null)
echo "decimals = $DEC"
[ "$DEC" = "7" ] || { echo "unexpected decimals, amounts below assume the token reports 7"; exit 1; }

LEDGER=$(stellar ledger latest --network $N | awk '/Sequence/ {print $2}')
UNTIL=$((LEDGER + 50000))          # allowance lifetime in ledgers, about 3 days
EXPIRY=$(( $(date +%s) + 3600 ))   # mandate expires in one hour

log "Owner approves the mandate once: cap 100 $CODE, alice and bob only, 1 hour"
invoke "$MANDATE" sp-owner init \
  --owner "$OWNER" --agent "$AGENT" --token "$TOKEN" --cap $((100 * UNIT)) \
  --expiry $EXPIRY --recipients "[\"$ALICE\",\"$BOB\"]" --allowance_until_ledger $UNTIL

pay() { invoke "$MANDATE" sp-agent pay --recipient "$1" --amount "$2"; }

log "Agent pays alice 40 $CODE (inside the cap)"
pay "$ALICE" $((40 * UNIT))
log "Agent pays bob 50 $CODE (inside the cap, 90 of 100 used)"
pay "$BOB" $((50 * UNIT))

log "Agent tries to pay alice 20 $CODE (would reach 110 of 100): must be rejected"
if pay "$ALICE" $((20 * UNIT)); then
  echo "UNEXPECTED: over-cap payout went through"; exit 1
else
  echo ">> rejected as expected (CapExceeded, error #9)"
fi

log "Final state"
stellar contract invoke --id "$MANDATE" --source sp-owner --network $N -- remaining 2>/dev/null
for k in owner alice bob; do
  printf '%s balance: ' "$k"
  stellar contract invoke --id "$TOKEN" --source sp-owner --network $N -- balance --id "$(addr $k)" 2>/dev/null
done

echo
echo "Transactions are in demo-output.log. Explorer base: $EXPLORER/<hash>"
