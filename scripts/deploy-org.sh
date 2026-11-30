#!/usr/bin/env bash
# Deploys a payroll contract for one organization on Stellar testnet and funds
# its treasury. Organization creation from the app is not built for Stellar, so
# this stands in for the factory.
#
# The creator must be a signer and must be a key in the Stellar CLI keystore,
# because `init` needs its signature. The other signers only need an address, so
# a Freighter account can be listed without its secret ever leaving Freighter.
#
#   CREATOR_KEY=dz-s1 \
#   SIGNERS="G...,G...,G..." QUORUM=2 \
#   TOKEN=C... DEPOSIT=50 \
#   ./scripts/deploy-org.sh
#
# Testnet only.
set -euo pipefail
export PATH=/opt/homebrew/bin:$PATH   # needs the newer stellar CLI

N=testnet
UNIT=10000000   # 7 decimals, checked against the token below
: "${CREATOR_KEY:?CREATOR_KEY is required (a key in the Stellar CLI keystore)}"
: "${SIGNERS:?SIGNERS is required (comma separated G addresses, creator included)}"
: "${TOKEN:?TOKEN is required (the token contract id, C...)}"
QUORUM=${QUORUM:-2}
DEPOSIT=${DEPOSIT:-0}

cd "$(dirname "$0")/.."
CREATOR=$(stellar keys address "$CREATOR_KEY")
case ",$SIGNERS," in *",$CREATOR,"*) ;; *) echo "creator $CREATOR is not in SIGNERS"; exit 1 ;; esac

DEC=$(stellar contract invoke --id "$TOKEN" --source "$CREATOR_KEY" --network $N -- decimals 2>/dev/null)
[ "$DEC" = "7" ] || { echo "token reports $DEC decimals, this script assumes 7"; exit 1; }

echo "== build"
stellar contract build >/dev/null

echo "== deploy"
PAYROLL=$(stellar contract deploy \
  --wasm target/wasm32v1-none/release/payroll.wasm --source "$CREATOR_KEY" --network $N 2>/dev/null | tail -1)

JSON=$(printf '%s' "$SIGNERS" | awk -F, '{printf "["; for(i=1;i<=NF;i++){printf "%s\"%s\"", (i>1?",":""), $i}; printf "]"}')

echo "== init: quorum $QUORUM of $(printf '%s' "$SIGNERS" | awk -F, '{print NF}')"
stellar contract invoke --id "$PAYROLL" --source "$CREATOR_KEY" --network $N -- \
  init --creator "$CREATOR" --token "$TOKEN" --signers "$JSON" --quorum "$QUORUM" >/dev/null 2>&1

if [ "$DEPOSIT" != "0" ]; then
  echo "== deposit $DEPOSIT from the creator"
  stellar contract invoke --id "$PAYROLL" --source "$CREATOR_KEY" --network $N -- \
    deposit --from "$CREATOR" --amount $((DEPOSIT * UNIT)) >/dev/null 2>&1
fi

echo
echo "payroll contract  $PAYROLL"
echo "signers           $SIGNERS (quorum $QUORUM)"
echo "treasury          $(stellar contract invoke --id "$PAYROLL" --source "$CREATOR_KEY" --network $N -- balance 2>/dev/null) base units"
