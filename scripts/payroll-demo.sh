#!/usr/bin/env bash
# Testnet demo of the payroll contract: three signers with quorum two, a batch
# that cannot run on one approval, runs on two, and cannot run twice.
# Testnet only. Keys live in the CLI keystore, not here.
set -euo pipefail
export PATH=/opt/homebrew/bin:$PATH   # needs the newer stellar CLI

N=testnet
CODE=tNGN
UNIT=10000000   # stroops per unit, for readability. Decimals are read from the token below.

log() { printf '\n== %s\n' "$*"; }
# Invoke a contract fn as <source>, logging output (it includes the tx hash).
invoke() { local id=$1 src=$2; shift 2
  stellar contract invoke --id "$id" --source "$src" --network $N -- "$@" 2>&1 | tee -a payroll-demo-output.log; }

cd "$(dirname "$0")/.."
: > payroll-demo-output.log

log "Build contracts"
stellar contract build >/dev/null

log "Create and fund testnet accounts (Friendbot, no real money)"
for k in issuer s1 s2 s3 alice bob; do
  stellar keys generate "dz-$k" --network $N --fund --overwrite >/dev/null 2>&1
done
addr() { stellar keys address "dz-$1"; }
ISSUER=$(addr issuer); S1=$(addr s1); S2=$(addr s2); S3=$(addr s3)
ALICE=$(addr alice); BOB=$(addr bob)
ASSET="$CODE:$ISSUER"
echo "asset  $ASSET (testnet stand-in, not a real naira asset)"

log "Trustlines for the funder, alice and bob"
for k in s1 alice bob; do
  stellar tx new change-trust --source "dz-$k" --line "$ASSET" --network $N >/dev/null
done

log "Issue 1000 $CODE to signer one, who funds the treasury"
stellar tx new payment --source dz-issuer --destination "$S1" \
  --asset "$ASSET" --amount $((1000 * UNIT)) --network $N >/dev/null

log "Deploy the asset contract and the payroll contract"
TOKEN=$(stellar contract asset deploy --asset "$ASSET" --source dz-issuer --network $N 2>/dev/null \
  || stellar contract id asset --asset "$ASSET" --network $N)
PAYROLL=$(stellar contract deploy \
  --wasm target/wasm32v1-none/release/payroll.wasm --source dz-s1 --network $N 2>/dev/null | tail -1)
echo "token   $TOKEN"
echo "payroll $PAYROLL"

log "Token decimals, read from the token"
DEC=$(stellar contract invoke --id "$TOKEN" --source dz-s1 --network $N -- decimals 2>/dev/null)
echo "decimals = $DEC"
[ "$DEC" = "7" ] || { echo "unexpected decimals, amounts below assume the token reports 7"; exit 1; }

log "Organization set up: three signers, quorum two"
invoke "$PAYROLL" dz-s1 init --creator "$S1" --token "$TOKEN" \
  --signers "[\"$S1\",\"$S2\",\"$S3\"]" --quorum 2

log "Signer one deposits 500 $CODE into the treasury"
invoke "$PAYROLL" dz-s1 deposit --from "$S1" --amount $((500 * UNIT))

log "Signer one raises a batch: alice 40, bob 60 (auto-approved by the creator)"
invoke "$PAYROLL" dz-s1 create_batch --signer "$S1" --name "demo-1" \
  --recipients "[\"$ALICE\",\"$BOB\"]" --amounts "[\"$((40 * UNIT))\",\"$((60 * UNIT))\"]"

log "Anyone tries to execute on one approval of two: must be rejected"
if invoke "$PAYROLL" dz-s3 execute_batch --name "demo-1"; then
  echo "UNEXPECTED: executed below quorum"; exit 1
else
  echo ">> rejected as expected (InsufficientApprovals, error #16)"
fi

log "Signer two approves, reaching quorum"
invoke "$PAYROLL" dz-s2 approve_batch --signer "$S2" --name "demo-1"

log "Signer three, not even an approver, triggers execution"
invoke "$PAYROLL" dz-s3 execute_batch --name "demo-1"

log "Executing the same batch again: must be rejected"
if invoke "$PAYROLL" dz-s3 execute_batch --name "demo-1"; then
  echo "UNEXPECTED: executed twice"; exit 1
else
  echo ">> rejected as expected (AlreadyExecuted, error #18)"
fi

log "Final balances"
printf 'treasury: '; stellar contract invoke --id "$PAYROLL" --source dz-s1 --network $N -- balance 2>/dev/null
for k in alice bob; do
  printf '%s: ' "$k"
  stellar contract invoke --id "$TOKEN" --source dz-s1 --network $N -- balance --id "$(addr $k)" 2>/dev/null
done

echo
echo "Transactions are in payroll-demo-output.log. Explorer base: https://stellar.expert/explorer/testnet/tx/<hash>"
