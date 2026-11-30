extern crate std;

use super::*;
use payroll::PayrollContractClient;
use soroban_sdk::{
    testutils::{Address as _, Events},
    token::{StellarAssetClient, TokenClient},
    vec, Address, Env, String,
};

// The compiled payroll contract, so the factory deploys the real code. Build it
// first with `stellar contract build`.
const PAYROLL_WASM: &[u8] = include_bytes!("../../../target/wasm32v1-none/release/payroll.wasm");

const UNIT: i128 = 10_000_000;

struct Setup<'a> {
    env: Env,
    factory: FactoryClient<'a>,
    token_id: Address,
    s1: Address,
    s2: Address,
    s3: Address,
}

fn setup<'a>() -> Setup<'a> {
    let env = Env::default();
    env.mock_all_auths();

    let hash = env.deployer().upload_contract_wasm(PAYROLL_WASM);
    let factory_id = env.register(Factory, (hash,));
    let factory = FactoryClient::new(&env, &factory_id);

    let issuer = Address::generate(&env);
    let sac = env.register_stellar_asset_contract_v2(issuer);

    Setup {
        factory,
        token_id: sac.address(),
        s1: Address::generate(&env),
        s2: Address::generate(&env),
        s3: Address::generate(&env),
        env,
    }
}

fn three(s: &Setup) -> Vec<Address> {
    vec![&s.env, s.s1.clone(), s.s2.clone(), s.s3.clone()]
}

#[test]
fn creates_a_working_payroll_contract() {
    let s = setup();
    let org = s.factory.create_org(&s.s1, &s.token_id, &three(&s), &2);

    let payroll = PayrollContractClient::new(&s.env, &org);
    assert_eq!(payroll.quorum(), 2);
    assert_eq!(payroll.signers(), three(&s));
    assert_eq!(payroll.token_decimals(), 7);

    // Fund it, raise a batch, approve to quorum and pay out, all on the instance
    // the factory made.
    StellarAssetClient::new(&s.env, &s.token_id).mint(&s.s1, &(100 * UNIT));
    payroll.deposit(&s.s1, &(50 * UNIT));
    let alice = Address::generate(&s.env);
    let name = String::from_str(&s.env, "march");
    payroll.create_batch(&s.s1, &name, &vec![&s.env, alice.clone()], &vec![&s.env, 10 * UNIT]);
    // Raising a batch counts as its creator's approval, so one more reaches quorum.
    payroll.approve_batch(&s.s2, &name);
    payroll.execute_batch(&name);
    assert_eq!(TokenClient::new(&s.env, &s.token_id).balance(&alice), 10 * UNIT);
}

#[test]
fn every_organization_gets_its_own_address_and_treasury() {
    let s = setup();
    let a = s.factory.create_org(&s.s1, &s.token_id, &three(&s), &2);
    let b = s.factory.create_org(&s.s1, &s.token_id, &three(&s), &3);
    assert_ne!(a, b);

    assert_eq!(PayrollContractClient::new(&s.env, &a).quorum(), 2);
    assert_eq!(PayrollContractClient::new(&s.env, &b).quorum(), 3);

    StellarAssetClient::new(&s.env, &s.token_id).mint(&s.s1, &(10 * UNIT));
    PayrollContractClient::new(&s.env, &a).deposit(&s.s1, &(10 * UNIT));
    assert_eq!(PayrollContractClient::new(&s.env, &a).balance(), 10 * UNIT);
    assert_eq!(PayrollContractClient::new(&s.env, &b).balance(), 0);
}

#[test]
fn records_organizations_in_order_and_by_creator() {
    let s = setup();
    assert_eq!(s.factory.org_count(), 0);
    assert_eq!(s.factory.org_at(&0), None);

    let a = s.factory.create_org(&s.s1, &s.token_id, &three(&s), &2);
    let b = s.factory.create_org(&s.s2, &s.token_id, &three(&s), &2);
    let c = s.factory.create_org(&s.s1, &s.token_id, &three(&s), &1);

    assert_eq!(s.factory.org_count(), 3);
    assert_eq!(s.factory.org_at(&0), Some(a.clone()));
    assert_eq!(s.factory.org_at(&1), Some(b.clone()));
    assert_eq!(s.factory.org_at(&3), None);
    assert_eq!(s.factory.orgs_of(&s.s1), vec![&s.env, a, c]);
    assert_eq!(s.factory.orgs_of(&s.s2), vec![&s.env, b]);
    assert_eq!(s.factory.orgs_of(&s.s3), Vec::new(&s.env));
}

#[test]
fn announces_each_organization() {
    let s = setup();
    s.factory.create_org(&s.s1, &s.token_id, &three(&s), &2);
    assert!(
        !s.env.events().all().events().is_empty(),
        "the new organization is announced so the backend can find it"
    );
}

#[test]
fn the_creator_must_authorise() {
    let env = Env::default();
    // No mocked auths here, so the creator has not signed.
    let hash = env.deployer().upload_contract_wasm(PAYROLL_WASM);
    let id = env.register(Factory, (hash,));
    let client = FactoryClient::new(&env, &id);
    let creator = Address::generate(&env);
    let token = Address::generate(&env);
    let signers = vec![&env, creator.clone()];
    assert!(client.try_create_org(&creator, &token, &signers, &1).is_err());
    assert_eq!(client.org_count(), 0);
}

#[test]
fn refuses_what_the_payroll_contract_refuses_and_records_nothing() {
    let s = setup();
    let outsider = Address::generate(&s.env);

    // The creator is not among the signers.
    let only_others = vec![&s.env, s.s2.clone(), s.s3.clone()];
    assert!(s.factory.try_create_org(&outsider, &s.token_id, &only_others, &1).is_err());
    // A quorum nobody could reach.
    assert!(s.factory.try_create_org(&s.s1, &s.token_id, &three(&s), &4).is_err());
    assert!(s.factory.try_create_org(&s.s1, &s.token_id, &three(&s), &0).is_err());
    // The same signer twice.
    let dup = vec![&s.env, s.s1.clone(), s.s1.clone()];
    assert!(s.factory.try_create_org(&s.s1, &s.token_id, &dup, &1).is_err());

    assert_eq!(s.factory.org_count(), 0);
    assert_eq!(s.factory.orgs_of(&s.s1), Vec::new(&s.env));
}

#[test]
fn a_refused_attempt_does_not_use_up_a_slot() {
    let s = setup();
    assert!(s.factory.try_create_org(&s.s1, &s.token_id, &three(&s), &9).is_err());
    let org = s.factory.create_org(&s.s1, &s.token_id, &three(&s), &2);
    assert_eq!(s.factory.org_at(&0), Some(org));
}

#[test]
fn an_organization_cannot_be_initialised_a_second_time() {
    let s = setup();
    let org = s.factory.create_org(&s.s1, &s.token_id, &three(&s), &2);
    let payroll = PayrollContractClient::new(&s.env, &org);
    let attacker = Address::generate(&s.env);
    let rogue = vec![&s.env, attacker.clone()];
    assert!(payroll.try_init(&attacker, &s.token_id, &rogue, &1).is_err());
    assert_eq!(payroll.signers(), three(&s));
}

#[test]
fn keeps_the_payroll_code_it_was_deployed_with() {
    let s = setup();
    let hash = s.env.deployer().upload_contract_wasm(PAYROLL_WASM);
    assert_eq!(s.factory.payroll_wasm_hash(), hash);
}
