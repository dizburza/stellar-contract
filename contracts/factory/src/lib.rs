#![no_std]
//! Creates one payroll contract per organization.
//!
//! The payroll code is uploaded to the network once and its hash is fixed when
//! the factory is deployed. Each organization is a new instance of that code,
//! deployed and initialised in the same transaction, so nobody can get between
//! the deploy and `init` and claim the signer set.

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, Address, Bytes, BytesN, ContractExecutable,
    Env, IntoVal, Symbol, Vec,
};

const LEDGERS_PER_DAY: u32 = 17_280;
const TTL_THRESHOLD: u32 = 30 * LEDGERS_PER_DAY;
const TTL_EXTEND_TO: u32 = 60 * LEDGERS_PER_DAY;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum Error {
    NotInitialized = 1,
}

#[contracttype]
enum Key {
    WasmHash,
    Count,
    // Organization number n, in creation order.
    Org(u64),
    // Organizations a given creator made.
    ByCreator(Address),
}

#[contractevent]
pub struct OrgCreated {
    #[topic]
    pub creator: Address,
    pub org: Address,
    pub index: u64,
}

#[contract]
pub struct Factory;

#[contractimpl]
impl Factory {
    /// The hash of the uploaded payroll code. It cannot be changed afterwards:
    /// swapping it would let a later organization run different code from the
    /// one people reviewed.
    pub fn __constructor(env: Env, payroll_wasm_hash: BytesN<32>) {
        env.storage().instance().set(&Key::WasmHash, &payroll_wasm_hash);
        env.storage().instance().set(&Key::Count, &0u64);
    }

    /// Deploys a payroll contract for an organization and initialises it with
    /// the given signers and quorum. The creator must be one of the signers and
    /// must authorise this call, and the payroll contract checks the rest.
    pub fn create_org(
        env: Env,
        creator: Address,
        token: Address,
        signers: Vec<Address>,
        quorum: u32,
    ) -> Result<Address, Error> {
        creator.require_auth();

        let wasm: BytesN<32> = env
            .storage()
            .instance()
            .get(&Key::WasmHash)
            .ok_or(Error::NotInitialized)?;
        let index: u64 = env.storage().instance().get(&Key::Count).unwrap_or(0);

        // The counter makes every salt unique, so an address cannot collide with
        // an earlier organization or be reserved by someone else in advance.
        let salt = env
            .crypto()
            .sha256(&Bytes::from_array(&env, &index.to_be_bytes()))
            .to_bytes();
        let org = env.deployer().with_current_contract(salt).deploy_contract(ContractExecutable::Wasm(wasm), ());

        env.invoke_contract::<()>(
            &org,
            &Symbol::new(&env, "init"),
            (creator.clone(), token, signers, quorum).into_val(&env),
        );

        env.storage().instance().set(&Key::Count, &(index + 1));
        env.storage()
            .instance()
            .extend_ttl(TTL_THRESHOLD, TTL_EXTEND_TO);

        let org_key = Key::Org(index);
        env.storage().persistent().set(&org_key, &org);
        env.storage()
            .persistent()
            .extend_ttl(&org_key, TTL_THRESHOLD, TTL_EXTEND_TO);

        let by_creator = Key::ByCreator(creator.clone());
        let mut mine: Vec<Address> = env
            .storage()
            .persistent()
            .get(&by_creator)
            .unwrap_or_else(|| Vec::new(&env));
        mine.push_back(org.clone());
        env.storage().persistent().set(&by_creator, &mine);
        env.storage()
            .persistent()
            .extend_ttl(&by_creator, TTL_THRESHOLD, TTL_EXTEND_TO);

        OrgCreated { creator, org: org.clone(), index }.publish(&env);
        Ok(org)
    }

    pub fn org_count(env: Env) -> u64 {
        env.storage().instance().get(&Key::Count).unwrap_or(0)
    }

    pub fn org_at(env: Env, index: u64) -> Option<Address> {
        env.storage().persistent().get(&Key::Org(index))
    }

    pub fn orgs_of(env: Env, creator: Address) -> Vec<Address> {
        env.storage()
            .persistent()
            .get(&Key::ByCreator(creator))
            .unwrap_or_else(|| Vec::new(&env))
    }

    pub fn payroll_wasm_hash(env: Env) -> Result<BytesN<32>, Error> {
        env.storage()
            .instance()
            .get(&Key::WasmHash)
            .ok_or(Error::NotInitialized)
    }
}

#[cfg(test)]
mod test;
