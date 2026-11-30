# stellar-payout

A capped payout mandate on Stellar (Soroban), proven on testnet.

A human approves a mandate once: a total cap, a list of recipients and an expiry. An agent key can then pay those recipients, up to the cap and before the expiry, and nothing else. Anything outside the mandate is rejected by the contract.

This is a proof of concept built for the Stellar Buildathon (Nigeria and Ghana). It is testnet only.

## How it works

One contract, [contracts/mandate](contracts/mandate/src/lib.rs):

* `init` is signed by the owner. It stores the mandate and sets a token allowance for the contract equal to the cap, in the same transaction. The allowance is a second cap, enforced by the token and not by our code.
* `pay(recipient, amount)` needs the agent's signature. It checks, in order: revoked, expired, recipient on the list, amount above zero, and `spent + amount <= cap`. Then it moves funds from the owner's wallet with `transfer_from`. This is the only path that moves funds.
* `revoke` is owner-only. It stops the agent and zeroes the allowance.
* Funds stay in the owner's wallet until each payout. Nothing is escrowed.
* Decimals are read from the token (`token_decimals`), never hardcoded in the contract.

## What is real and what is simulated

Real:

* The contract, deployed on Stellar testnet, with the owner, agent and recipients as separate accounts.
* The cap, expiry, recipient list and revoke logic, covered by 12 unit tests.
* The over-cap rejection, which comes from the deployed contract (`Error(Contract, #9)`, `CapExceeded`).

Simulated or not built:

* **The asset is a testnet stand-in.** `tNGN` is issued by a throwaway account in the demo. It is not a naira asset and has no peg or reserves. I looked for a verified naira asset on Stellar and did not find one I could rely on, so none is used.
* The "agent" is a plain key that the demo script signs with. There is no AI model, scheduler or UI in this repo.
* No anchors, on or off ramps, passkey accounts or fee sponsorship. These are ideas for later, not features.
* No mainnet use, no users and no audit.
* The rejected payout fails at transaction simulation, so it has no on-chain transaction hash. The demo prints the contract error instead.

## Run it

You need Rust with the `wasm32v1-none` target and the Stellar CLI (30.x tested).

```sh
cargo test                # 12 unit tests
./scripts/demo.sh         # full testnet run, about a minute
```

The script creates five throwaway testnet accounts funded by Friendbot (free), issues `tNGN`, deploys the asset contract and the mandate, then runs the flow. Keys are kept in the Stellar CLI keystore, not in this repo. Output is also written to `demo-output.log`, which is gitignored. The script puts `/opt/homebrew/bin` first on `PATH` so a Homebrew CLI wins over an older one in `~/.cargo/bin`. Change that line if your setup differs.

## Testnet run

Mandate: cap 100 `tNGN`, recipients alice and bob, expiry one hour after init. All three transactions below are confirmed successful on Horizon.

| Step | Result | Link |
|---|---|---|
| Owner approves the mandate once (`init`) | success | [91672e88](https://stellar.expert/explorer/testnet/tx/91672e88ffc7226579b22ed0cef5eb388e5b03fd6fb0f91430c09fe5cdd1002b) |
| Agent pays alice 40 | success | [0e939780](https://stellar.expert/explorer/testnet/tx/0e939780ff9aef42e023927e9fb51850f205cfc7042f352bcc336686a6f05add) |
| Agent pays bob 50 | success | [1d28201c](https://stellar.expert/explorer/testnet/tx/1d28201ce95cd39f32f71daf8ac725324d494da1789d457d475da5ed02a134dc) |
| Agent tries to pay alice 20 more (110 of 100) | rejected, `CapExceeded` | no hash, fails in simulation |

Final balances: owner 910, alice 40, bob 50, remaining cap 10.

Mandate contract: `CDIEUPIJM4ASSS3ROZJYTYSKVQJHNMF5FHJHXUGCLWLR2ITNUJUKEEMU`

Accounts (testnet, throwaway):

* Issuer `GDHDJ6F5YKO6IOJSSH3DQQXWWB4UKQKO2A4NYKETOVLAXNTPVMRIG4C2`
* Owner `GCNTCN5I44KJNYY4RGTCWW4Q3TD4YPF4PIXGW4ZT4ALSJ3NGOF5NDYYH`
* Agent `GC636JBZ6MPH5YP4F77Y5S5BA3C4KPUU5FXURBEEDSQWCNY6W4YPEMJR`
* Alice `GBJF6VVLDP5WREP3T5UU4A5RC2PGAFOOM2UR7EASQJV4H7GDGLJCPJKD`
* Bob `GDE3QRK57RNODBHCA5T5QIJBEKFXW2T3XCFR22BY6HSGOPL2T4TKIGQL`

Each run of the script makes new accounts and contracts, so the links above are from one specific run.

## Limits

* One mandate per contract instance. Deploy another for another mandate.
* One token per mandate.
* The expiry uses ledger time, which can drift a few seconds from wall-clock time.
* Not audited. Do not use with real funds.
