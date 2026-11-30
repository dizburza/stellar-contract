extern crate std;

use super::*;
use soroban_sdk::{
    testutils::{Address as _, Ledger},
    token::{StellarAssetClient, TokenClient},
    vec, Address, Env, String,
};

const UNIT: i128 = 10_000_000; // 7 decimals, checked against the token below
const T0: u64 = 1_000;

struct Setup<'a> {
    env: Env,
    client: PayrollContractClient<'a>,
    token: TokenClient<'a>,
    token_id: Address,
    s1: Address,
    s2: Address,
    s3: Address,
    alice: Address,
    bob: Address,
}

fn name(env: &Env, s: &str) -> String {
    String::from_str(env, s)
}

fn setup<'a>() -> Setup<'a> {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(T0);

    let issuer = Address::generate(&env);
    let sac = env.register_stellar_asset_contract_v2(issuer);
    let token = TokenClient::new(&env, &sac.address());
    let funder = Address::generate(&env);
    StellarAssetClient::new(&env, &sac.address()).mint(&funder, &(1_000 * UNIT));

    let s1 = Address::generate(&env);
    let s2 = Address::generate(&env);
    let s3 = Address::generate(&env);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);

    let id = env.register(PayrollContract, ());
    let client = PayrollContractClient::new(&env, &id);
    client.init(
        &s1,
        &sac.address(),
        &vec![&env, s1.clone(), s2.clone(), s3.clone()],
        &2,
    );
    client.deposit(&funder, &(500 * UNIT));

    Setup { env, client, token, token_id: sac.address(), s1, s2, s3, alice, bob }
}

fn raise(s: &Setup, who: &Address, batch: &str, a: i128, b: i128) {
    s.client.create_batch(
        who,
        &name(&s.env, batch),
        &vec![&s.env, s.alice.clone(), s.bob.clone()],
        &vec![&s.env, a, b],
    );
}

#[test]
fn init_rejects_bad_quorum_and_signers() {
    let env = Env::default();
    env.mock_all_auths();
    let sac = env.register_stellar_asset_contract_v2(Address::generate(&env));
    let a = Address::generate(&env);
    let b = Address::generate(&env);
    let outsider = Address::generate(&env);
    let fresh = || {
        let id = env.register(PayrollContract, ());
        PayrollContractClient::new(&env, &id)
    };

    let c = fresh();
    let r = c.try_init(&a, &sac.address(), &vec![&env, a.clone(), b.clone()], &0);
    assert_eq!(r, Err(Ok(Error::InvalidQuorum)));
    let r = fresh().try_init(&a, &sac.address(), &vec![&env, a.clone(), b.clone()], &3);
    assert_eq!(r, Err(Ok(Error::InvalidQuorum)));
    let r = fresh().try_init(&a, &sac.address(), &vec![&env, a.clone(), a.clone()], &1);
    assert_eq!(r, Err(Ok(Error::DuplicateSigner)));
    let r = fresh().try_init(&a, &sac.address(), &vec![&env], &1);
    assert_eq!(r, Err(Ok(Error::InvalidSigners)));
    // The creator has to be one of the signers.
    let r = fresh().try_init(&outsider, &sac.address(), &vec![&env, a.clone(), b.clone()], &1);
    assert_eq!(r, Err(Ok(Error::InvalidSigners)));
}

#[test]
fn init_only_once() {
    let s = setup();
    let r = s.client.try_init(
        &s.s1,
        &s.token_id,
        &vec![&s.env, s.s1.clone(), s.s2.clone()],
        &1,
    );
    assert_eq!(r, Err(Ok(Error::AlreadyInitialized)));
}

#[test]
fn deposit_rejects_zero() {
    let s = setup();
    let r = s.client.try_deposit(&s.s1, &0);
    assert_eq!(r, Err(Ok(Error::InvalidAmount)));
}

#[test]
fn create_is_signer_only_and_auto_approves() {
    let s = setup();
    let outsider = Address::generate(&s.env);
    let r = s.client.try_create_batch(
        &outsider,
        &name(&s.env, "march"),
        &vec![&s.env, s.alice.clone()],
        &vec![&s.env, UNIT],
    );
    assert_eq!(r, Err(Ok(Error::NotSigner)));

    raise(&s, &s.s1, "march", 40 * UNIT, 60 * UNIT);
    let n = name(&s.env, "march");
    assert_eq!(s.client.approval_count(&n), 1);
    assert!(s.client.has_approved(&n, &s.s1));
    assert!(!s.client.has_approved(&n, &s.s2));
}

#[test]
fn create_validates_input() {
    let s = setup();
    let n = name(&s.env, "march");
    let one = vec![&s.env, s.alice.clone()];

    let r = s.client.try_create_batch(&s.s1, &name(&s.env, ""), &one, &vec![&s.env, UNIT]);
    assert_eq!(r, Err(Ok(Error::InvalidBatchName)));
    let r = s.client.try_create_batch(&s.s1, &n, &one, &vec![&s.env, UNIT, UNIT]);
    assert_eq!(r, Err(Ok(Error::ArrayMismatch)));
    let r = s.client.try_create_batch(&s.s1, &n, &vec![&s.env], &vec![&s.env]);
    assert_eq!(r, Err(Ok(Error::InvalidBatchSize)));
    let r = s.client.try_create_batch(&s.s1, &n, &one, &vec![&s.env, 0i128]);
    assert_eq!(r, Err(Ok(Error::InvalidAmount)));
    let r = s.client.try_create_batch(&s.s1, &n, &one, &vec![&s.env, -5i128]);
    assert_eq!(r, Err(Ok(Error::InvalidAmount)));
    let r = s.client.try_create_batch(&s.s1, &n, &one, &vec![&s.env, 501 * UNIT]);
    assert_eq!(r, Err(Ok(Error::InsufficientBalance)));

    raise(&s, &s.s1, "march", UNIT, UNIT);
    let r = s.client.try_create_batch(&s.s1, &n, &one, &vec![&s.env, UNIT]);
    assert_eq!(r, Err(Ok(Error::BatchAlreadyExists)));
}

#[test]
fn create_rejects_oversized_batch() {
    let s = setup();
    let mut recipients = vec![&s.env];
    let mut amounts = vec![&s.env];
    for _ in 0..101 {
        recipients.push_back(Address::generate(&s.env));
        amounts.push_back(1i128);
    }
    let r = s.client.try_create_batch(&s.s1, &name(&s.env, "big"), &recipients, &amounts);
    assert_eq!(r, Err(Ok(Error::InvalidBatchSize)));
}

#[test]
fn approve_rules() {
    let s = setup();
    raise(&s, &s.s1, "march", UNIT, UNIT);
    let n = name(&s.env, "march");

    assert_eq!(s.client.try_approve_batch(&s.s1, &n), Err(Ok(Error::AlreadyApproved)));
    let outsider = Address::generate(&s.env);
    assert_eq!(s.client.try_approve_batch(&outsider, &n), Err(Ok(Error::NotSigner)));
    let missing = name(&s.env, "nope");
    assert_eq!(s.client.try_approve_batch(&s.s2, &missing), Err(Ok(Error::BatchNotFound)));

    s.client.approve_batch(&s.s2, &n);
    assert_eq!(s.client.approval_count(&n), 2);
}

#[test]
fn revoke_then_approve_again() {
    let s = setup();
    raise(&s, &s.s1, "march", UNIT, UNIT);
    let n = name(&s.env, "march");

    assert_eq!(s.client.try_revoke_approval(&s.s2, &n), Err(Ok(Error::NotApproved)));
    s.client.revoke_approval(&s.s1, &n);
    assert_eq!(s.client.approval_count(&n), 0);
    s.client.approve_batch(&s.s1, &n);
    assert_eq!(s.client.approval_count(&n), 1);
}

#[test]
fn execute_needs_quorum_then_pays_everyone() {
    let s = setup();
    raise(&s, &s.s1, "march", 40 * UNIT, 60 * UNIT);
    let n = name(&s.env, "march");

    assert!(!s.client.is_executable(&n));
    assert_eq!(s.client.try_execute_batch(&n), Err(Ok(Error::InsufficientApprovals)));

    s.client.approve_batch(&s.s2, &n);
    assert!(s.client.is_executable(&n));
    s.client.execute_batch(&n);

    assert_eq!(s.token.balance(&s.alice), 40 * UNIT);
    assert_eq!(s.token.balance(&s.bob), 60 * UNIT);
    assert_eq!(s.client.balance(), 400 * UNIT);
    assert!(s.client.get_batch(&n).executed);
    assert!(!s.client.is_executable(&n));
}

#[test]
fn revoking_below_quorum_blocks_execution() {
    let s = setup();
    raise(&s, &s.s1, "march", UNIT, UNIT);
    let n = name(&s.env, "march");
    s.client.approve_batch(&s.s2, &n);
    s.client.revoke_approval(&s.s2, &n);
    assert_eq!(s.client.try_execute_batch(&n), Err(Ok(Error::InsufficientApprovals)));
}

#[test]
fn execute_only_once() {
    let s = setup();
    raise(&s, &s.s1, "march", UNIT, UNIT);
    let n = name(&s.env, "march");
    s.client.approve_batch(&s.s2, &n);
    s.client.execute_batch(&n);
    assert_eq!(s.client.try_execute_batch(&n), Err(Ok(Error::AlreadyExecuted)));
    assert_eq!(s.client.try_approve_batch(&s.s3, &n), Err(Ok(Error::AlreadyExecuted)));
    assert_eq!(s.token.balance(&s.alice), UNIT);
}

#[test]
fn execute_rejects_after_expiry() {
    let s = setup();
    raise(&s, &s.s1, "march", UNIT, UNIT);
    let n = name(&s.env, "march");
    s.client.approve_batch(&s.s2, &n);
    s.env.ledger().set_timestamp(T0 + BATCH_LIFETIME_SECS + 1);
    assert_eq!(s.client.try_execute_batch(&n), Err(Ok(Error::BatchExpired)));
    assert_eq!(s.client.try_approve_batch(&s.s3, &n), Err(Ok(Error::BatchExpired)));
    assert!(!s.client.is_executable(&n));
}

#[test]
fn execute_still_allowed_at_the_expiry_second() {
    let s = setup();
    raise(&s, &s.s1, "march", UNIT, UNIT);
    let n = name(&s.env, "march");
    s.client.approve_batch(&s.s2, &n);
    s.env.ledger().set_timestamp(T0 + BATCH_LIFETIME_SECS);
    s.client.execute_batch(&n);
    assert_eq!(s.token.balance(&s.bob), UNIT);
}

// Two batches can each pass the balance check against the same money.
#[test]
fn second_batch_fails_cleanly_when_funds_ran_out() {
    let s = setup();
    raise(&s, &s.s1, "first", 200 * UNIT, 200 * UNIT);
    raise(&s, &s.s1, "second", 200 * UNIT, 200 * UNIT);
    let first = name(&s.env, "first");
    let second = name(&s.env, "second");
    s.client.approve_batch(&s.s2, &first);
    s.client.approve_batch(&s.s2, &second);

    s.client.execute_batch(&first);
    assert_eq!(s.client.try_execute_batch(&second), Err(Ok(Error::InsufficientBalance)));
    assert!(!s.client.get_batch(&second).executed);
}

#[test]
fn cancel_rules_before_expiry() {
    let s = setup();
    raise(&s, &s.s1, "march", UNIT, UNIT);
    let n = name(&s.env, "march");

    // s2 never approved, so it cannot withdraw the batch yet.
    assert_eq!(s.client.try_cancel_batch(&s.s2, &n), Err(Ok(Error::NotApproved)));
    let outsider = Address::generate(&s.env);
    assert_eq!(s.client.try_cancel_batch(&outsider, &n), Err(Ok(Error::NotSigner)));

    s.client.cancel_batch(&s.s1, &n);
    assert!(s.client.get_batch(&n).cancelled);
    assert_eq!(s.client.try_cancel_batch(&s.s1, &n), Err(Ok(Error::AlreadyCancelled)));
}

#[test]
fn cancelled_batch_cannot_run_or_be_approved() {
    let s = setup();
    raise(&s, &s.s1, "march", UNIT, UNIT);
    let n = name(&s.env, "march");
    s.client.approve_batch(&s.s2, &n);
    s.client.cancel_batch(&s.s1, &n);
    assert_eq!(s.client.try_execute_batch(&n), Err(Ok(Error::AlreadyCancelled)));
    assert_eq!(s.client.try_approve_batch(&s.s3, &n), Err(Ok(Error::AlreadyCancelled)));
    assert!(!s.client.is_executable(&n));
}

#[test]
fn any_signer_can_close_out_an_expired_batch() {
    let s = setup();
    raise(&s, &s.s1, "march", UNIT, UNIT);
    let n = name(&s.env, "march");
    s.env.ledger().set_timestamp(T0 + BATCH_LIFETIME_SECS + 1);
    s.client.cancel_batch(&s.s3, &n);
    assert!(s.client.get_batch(&n).cancelled);
}

#[test]
fn cannot_cancel_after_execution() {
    let s = setup();
    raise(&s, &s.s1, "march", UNIT, UNIT);
    let n = name(&s.env, "march");
    s.client.approve_batch(&s.s2, &n);
    s.client.execute_batch(&n);
    assert_eq!(s.client.try_cancel_batch(&s.s1, &n), Err(Ok(Error::AlreadyExecuted)));
}

#[test]
fn views_report_state() {
    let s = setup();
    raise(&s, &s.s1, "march", UNIT, UNIT);
    raise(&s, &s.s2, "april", UNIT, UNIT);
    assert_eq!(s.client.batch_names().len(), 2);
    assert_eq!(s.client.quorum(), 2);
    assert_eq!(s.client.signers().len(), 3);
    assert!(!s.client.is_executable(&name(&s.env, "missing")));
}

#[test]
fn decimals_come_from_token() {
    let s = setup();
    assert_eq!(s.client.token_decimals(), 7);
    assert_eq!(s.client.token_decimals(), s.token.decimals());
}

#[test]
fn signer_actions_require_the_signers_signature() {
    let s = setup();
    raise(&s, &s.s1, "march", UNIT, UNIT);
    let n = name(&s.env, "march");
    s.client.approve_batch(&s.s2, &n);
    let auths = s.env.auths();
    let (who, _) = auths.last().unwrap();
    assert_eq!(*who, s.s2);
}
