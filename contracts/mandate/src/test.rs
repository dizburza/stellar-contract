extern crate std;

use super::*;
use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::{StellarAssetClient, TokenClient},
    vec, Address, Env,
};

const UNIT: i128 = 10_000_000; // 7 decimals, checked against the token below

struct Setup<'a> {
    env: Env,
    client: MandateContractClient<'a>,
    token: TokenClient<'a>,
    owner: Address,
    agent: Address,
    alice: Address,
    bob: Address,
}

fn setup<'a>() -> Setup<'a> {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000);

    let issuer = Address::generate(&env);
    let sac = env.register_stellar_asset_contract_v2(issuer);
    let token = TokenClient::new(&env, &sac.address());
    let owner = Address::generate(&env);
    StellarAssetClient::new(&env, &sac.address()).mint(&owner, &(1_000 * UNIT));

    let agent = Address::generate(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);

    let id = env.register(MandateContract, ());
    let client = MandateContractClient::new(&env, &id);
    client.init(
        &owner,
        &agent,
        &sac.address(),
        &(100 * UNIT),
        &5_000,
        &vec![&env, alice.clone(), bob.clone()],
        &1_000,
    );
    Setup { env, client, token, owner, agent, alice, bob }
}

#[test]
fn pays_within_cap() {
    let s = setup();
    s.client.pay(&s.alice, &(40 * UNIT));
    s.client.pay(&s.bob, &(60 * UNIT));
    assert_eq!(s.token.balance(&s.alice), 40 * UNIT);
    assert_eq!(s.token.balance(&s.bob), 60 * UNIT);
    assert_eq!(s.token.balance(&s.owner), 900 * UNIT);
    assert_eq!(s.client.remaining(), 0);
}

#[test]
fn rejects_single_payout_over_cap() {
    let s = setup();
    let r = s.client.try_pay(&s.alice, &(100 * UNIT + 1));
    assert_eq!(r, Err(Ok(Error::CapExceeded)));
    assert_eq!(s.token.balance(&s.alice), 0);
}

#[test]
fn rejects_cumulative_over_cap() {
    let s = setup();
    s.client.pay(&s.alice, &(70 * UNIT));
    let r = s.client.try_pay(&s.bob, &(30 * UNIT + 1));
    assert_eq!(r, Err(Ok(Error::CapExceeded)));
    assert_eq!(s.client.remaining(), 30 * UNIT);
}

#[test]
fn rejects_after_expiry() {
    let s = setup();
    s.env.ledger().set_timestamp(5_000);
    let r = s.client.try_pay(&s.alice, &UNIT);
    assert_eq!(r, Err(Ok(Error::Expired)));
}

#[test]
fn rejects_unlisted_recipient() {
    let s = setup();
    let eve = Address::generate(&s.env);
    let r = s.client.try_pay(&eve, &UNIT);
    assert_eq!(r, Err(Ok(Error::RecipientNotAllowed)));
}

#[test]
fn rejects_zero_and_negative_amounts() {
    let s = setup();
    assert_eq!(s.client.try_pay(&s.alice, &0), Err(Ok(Error::BadAmount)));
    assert_eq!(s.client.try_pay(&s.alice, &-5), Err(Ok(Error::BadAmount)));
}

#[test]
fn pay_requires_agent_signature() {
    let s = setup();
    // The first recorded auth is the address that had to sign the call.
    s.client.pay(&s.alice, &UNIT);
    let auths = s.env.auths();
    assert_eq!(auths[0].0, s.agent);
}

#[test]
fn revoke_stops_payouts_and_clears_allowance() {
    let s = setup();
    s.client.pay(&s.alice, &UNIT);
    s.client.revoke();
    assert_eq!(s.client.try_pay(&s.alice, &UNIT), Err(Ok(Error::Revoked)));
    assert_eq!(s.token.allowance(&s.owner, &s.client.address), 0);
}

#[test]
fn init_only_once() {
    let s = setup();
    let m = s.client.mandate();
    let r = s.client.try_init(
        &s.owner, &s.agent, &m.token, &UNIT, &9_000, &m.recipients, &1_000,
    );
    assert_eq!(r, Err(Ok(Error::AlreadyInitialized)));
}

#[test]
fn init_rejects_bad_cap_and_expiry() {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000);
    let sac = env.register_stellar_asset_contract_v2(Address::generate(&env));
    let who = Address::generate(&env);
    let id = env.register(MandateContract, ());
    let c = MandateContractClient::new(&env, &id);
    let none = vec![&env, who.clone()];
    assert_eq!(
        c.try_init(&who, &who, &sac.address(), &0, &5_000, &none, &1_000),
        Err(Ok(Error::BadCap))
    );
    assert_eq!(
        c.try_init(&who, &who, &sac.address(), &UNIT, &1_000, &none, &1_000),
        Err(Ok(Error::BadExpiry))
    );
}

#[test]
fn decimals_come_from_token() {
    let s = setup();
    assert_eq!(s.client.token_decimals(), s.token.decimals());
    assert_eq!(10i128.pow(s.token.decimals()), UNIT);
}

#[test]
fn token_allowance_is_a_second_cap() {
    let s = setup();
    assert_eq!(s.token.allowance(&s.owner, &s.client.address), 100 * UNIT);
    s.client.pay(&s.alice, &(25 * UNIT));
    assert_eq!(s.token.allowance(&s.owner, &s.client.address), 75 * UNIT);
}
