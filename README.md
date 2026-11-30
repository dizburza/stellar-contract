# stellar-contract

Dizburza on Stellar (Soroban), proven on testnet.

Dizburza is a payroll and banking platform whose core is multisig batch payroll: signers approve a batch, and it pays out only once quorum is reached. This repo is the Stellar side of that core, written in Rust. It sits next to `smart-contract/`, the original Solidity version, and is meant to be plugged into the same backend.

Built for the Stellar Buildathon (Nigeria and Ghana). Testnet only.

## Contracts

### payroll

[contracts/payroll](contracts/payroll/src/lib.rs) is the batch payroll contract, ported from `Dizburza.sol`.

* `init` fixes the token, the signers and the quorum. Quorum of zero, or above the number of signers, is refused, as are duplicate signers and a creator who is not a signer.
* `deposit` moves tokens into the contract.
* `create_batch` is signer-only. A batch is a name, recipients and amounts, capped at 100 recipients, with a 30 day lifetime. The creator's approval is recorded in the same call.
* `approve_batch` and `revoke_approval` are signer-only. One approval per signer. The approval count is the length of the approvals list and is never a stored number.
* `execute_batch` needs approvals at or above quorum. It takes no signature, so anyone can trigger it once quorum is met. It rechecks the balance first, since funds are not reserved at creation. It marks the batch executed before any transfer.
* `cancel_batch` is signer-only. Before expiry only a signer who approved can cancel. After expiry any signer can close the batch out.
* Decimals are read from the token (`token_decimals`), never hardcoded.

Left out on purpose: signer-set changes, the bootstrap latch and `signerEpoch`. Signers and quorum are fixed at `init`, so approvals can never outlive the set that gave them. On the EVM side they change only by quorum vote.

### mandate

[contracts/mandate](contracts/mandate/src/lib.rs) is a separate, smaller idea: a capped payout mandate for an agent. An owner approves a total cap, a recipient list and an expiry once. An agent key can then pay those recipients up to the cap and nothing else. `init` also sets a token allowance equal to the cap, which is a second cap enforced by the token. `revoke` stops the agent and zeroes the allowance.

## What is real and what is simulated

Real:

* Both contracts, deployed on Stellar testnet, with the signers, owner, agent and recipients as separate accounts.
* The rules above, covered by 21 unit tests for payroll and 12 for the mandate.
* The rejections shown below, which come from the deployed contracts.

Simulated or not built:

* **The asset is a testnet stand-in.** `tNGN` is issued by a throwaway account in each demo. It is not a naira asset and has no peg or reserves. No verified naira asset on Stellar was found, so none is used.
* No backend or frontend is wired to these contracts yet. The demos drive them with the Stellar CLI.
* No anchors, on or off ramps, passkey accounts or fee sponsorship.
* No mainnet use, no users and no audit.
* A rejected call fails at transaction simulation, so it has no on-chain hash. The demo prints the contract error instead.

## Run it

You need Rust with the `wasm32v1-none` target and the Stellar CLI (30.x tested).

```sh
cargo test                       # 21 payroll tests and 12 mandate tests
./scripts/payroll-demo.sh        # payroll on testnet, about a minute
./scripts/demo.sh                # mandate on testnet
```

Each script creates throwaway testnet accounts funded by Friendbot (free), issues `tNGN`, deploys the asset contract and the contract under test, then runs the flow. Keys are kept in the Stellar CLI keystore, not in this repo. Output goes to a gitignored log. The scripts put `/opt/homebrew/bin` first on `PATH` so a Homebrew CLI wins over an older one in `~/.cargo/bin`. Change that line if your setup differs.

## Payroll testnet run

Three signers, quorum two, a batch of alice 40 and bob 60. All transactions below succeeded.

| Step | Result | Link |
|---|---|---|
| `init`: three signers, quorum two | success | [488c8410](https://stellar.expert/explorer/testnet/tx/488c8410927620be85647a4ce51cb5b52275ee09e0c5c3f81a4c04067263a1d5) |
| `deposit` 500 | success | [c68d37ab](https://stellar.expert/explorer/testnet/tx/c68d37abc9d5a141eebb67cb3a40fe4d96b038de2333ca8e92cd30776de66afb) |
| `create_batch` (auto-approved by the creator) | success | [5f97d321](https://stellar.expert/explorer/testnet/tx/5f97d321ef329cf9e6bb7f580f9b999199c78bfa66198a796990f49bad0fb6b9) |
| `execute_batch` on one approval of two | rejected, `InsufficientApprovals` (#16) | no hash, fails in simulation |
| `approve_batch` by the second signer | success | [14e2377a](https://stellar.expert/explorer/testnet/tx/14e2377a12ed58e8bd06c59f8a7ccd314762e74f58cd0275104fbc4d992fc6a9) |
| `execute_batch`, triggered by the third signer | success, pays alice and bob | [475347fc](https://stellar.expert/explorer/testnet/tx/475347fc700e6db746c43018f073002b88c99ec5f88de5f5a5e75dfb0e3d2362) |
| `execute_batch` again | rejected, `AlreadyExecuted` (#18) | no hash, fails in simulation |

Final balances: treasury 400, alice 40, bob 60.

Payroll contract: `CDQTUT4MADXTC46G2NHQSPNF44O24XI5BIXRXJAUP4AIMSD7B5AAYALF`
Asset contract: `CDPWDR4JRCPBWIPDZU7VV6ABHFNATAYG3JWLY2YXARWW2H4GUENASSM7`

Each run of the script makes new accounts and contracts, so these links are from one specific run.

## Mandate testnet run

Cap 100 `tNGN`, recipients alice and bob, expiry one hour after init.

| Step | Result | Link |
|---|---|---|
| Owner approves the mandate once (`init`) | success | [91672e88](https://stellar.expert/explorer/testnet/tx/91672e88ffc7226579b22ed0cef5eb388e5b03fd6fb0f91430c09fe5cdd1002b) |
| Agent pays alice 40 | success | [0e939780](https://stellar.expert/explorer/testnet/tx/0e939780ff9aef42e023927e9fb51850f205cfc7042f352bcc336686a6f05add) |
| Agent pays bob 50 | success | [1d28201c](https://stellar.expert/explorer/testnet/tx/1d28201ce95cd39f32f71daf8ac725324d494da1789d457d475da5ed02a134dc) |
| Agent tries to pay alice 20 more (110 of 100) | rejected, `CapExceeded` (#9) | no hash, fails in simulation |

Final balances: owner 910, alice 40, bob 50, remaining cap 10.

Mandate contract: `CDIEUPIJM4ASSS3ROZJYTYSKVQJHNMF5FHJHXUGCLWLR2ITNUJUKEEMU`

## Limits

* Signers and quorum cannot change after `init`.
* One token per organization.
* Expiry uses ledger time, which can drift a few seconds from wall-clock time.
* Batch names are unique per contract and cannot be reused.
* Not audited. Do not use with real funds.

## Factory

`contracts/factory` creates one payroll contract per organization, the way the EVM factory does. The payroll code is uploaded once and the factory keeps its hash. `create_org(creator, token, signers, quorum)` deploys a new instance from that hash and runs `init` in the same transaction, so nobody can claim the signer set between the two. It returns the new contract's address and emits `OrgCreated`.

Testnet run: factory `CBDMZQYC35ZYYEFXJEVHTGTBRJ3N76B3I3G6KZ23CFXLRT7N7GKA3ZDR`, which made organization `CCRTQG2OTCYWSHEVJVFEGJMFYZGYAYUEKRVW6GVQSENQ6E53Q7NDH2W6` ([tx](https://stellar.expert/explorer/testnet/tx/4de19548d405ecb0206b4cbb2e46e8f3ed39cf097ea1df70092ac900600fa79d)).

```
stellar contract build
HASH=$(stellar contract upload --wasm target/wasm32v1-none/release/payroll.wasm --source <key> --network testnet)
stellar contract deploy --wasm target/wasm32v1-none/release/factory.wasm --source <key> --network testnet -- --payroll_wasm_hash $HASH
stellar contract invoke --id <factory> --source <key> --network testnet -- create_org --creator <G> --token <C> --signers '["G..","G.."]' --quorum 2
```

The factory tests deploy the compiled payroll code, so run `stellar contract build` before `cargo test`.
