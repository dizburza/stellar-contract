#![no_std]
//! Multisig batch payroll, ported from the Dizburza EVM contract.
//!
//! An organization has a fixed set of signers and a quorum. A signer raises a
//! batch of payouts, signers approve it, and once approvals reach quorum anyone
//! may execute it. Funds sit in the contract until then.
//!
//! Left out on purpose: signer-set changes and the bootstrap latch. Here the
//! signers and quorum are fixed at init, so approvals can never outlive the set
//! that gave them and no epoch counter is needed.

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, token, Address, Env,
    String, Vec,
};

const MAX_BATCH_SIZE: u32 = 100;
const BATCH_LIFETIME_SECS: u64 = 30 * 24 * 60 * 60;

// Soroban state expires unless extended, so every write pushes the lifetime out.
const LEDGERS_PER_DAY: u32 = 17_280;
const TTL_THRESHOLD: u32 = 30 * LEDGERS_PER_DAY;
const TTL_EXTEND_TO: u32 = 60 * LEDGERS_PER_DAY;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum Error {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    InvalidSigners = 3,
    DuplicateSigner = 4,
    InvalidQuorum = 5,
    NotSigner = 6,
    InvalidAmount = 7,
    InvalidBatchName = 8,
    BatchAlreadyExists = 9,
    BatchNotFound = 10,
    ArrayMismatch = 11,
    InvalidBatchSize = 12,
    InsufficientBalance = 13,
    AlreadyApproved = 14,
    NotApproved = 15,
    InsufficientApprovals = 16,
    BatchExpired = 17,
    AlreadyExecuted = 18,
    AlreadyCancelled = 19,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Config {
    pub token: Address,
    pub signers: Vec<Address>,
    pub quorum: u32,
}

// The approval count is the length of `approvals`, never a stored number, so it
// cannot drift from the signers behind it.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Batch {
    pub creator: Address,
    pub recipients: Vec<Address>,
    pub amounts: Vec<i128>,
    pub approvals: Vec<Address>,
    pub executed: bool,
    pub cancelled: bool,
    pub submitted_at: u64,
    pub expires_at: u64,
}

#[contracttype]
enum Key {
    Config,
    BatchNames,
    Batch(String),
}

#[contractevent]
pub struct Deposited {
    #[topic]
    pub from: Address,
    pub amount: i128,
}

#[contractevent]
pub struct BatchCreated {
    #[topic]
    pub name: String,
    pub creator: Address,
    pub expires_at: u64,
}

#[contractevent]
pub struct BatchApproved {
    #[topic]
    pub name: String,
    pub signer: Address,
}

#[contractevent]
pub struct BatchRevoked {
    #[topic]
    pub name: String,
    pub signer: Address,
}

#[contractevent]
pub struct BatchExecuted {
    #[topic]
    pub name: String,
    pub total: i128,
}

#[contractevent]
pub struct BatchCancelled {
    #[topic]
    pub name: String,
    pub signer: Address,
}

fn config(env: &Env) -> Result<Config, Error> {
    let cfg = env
        .storage()
        .instance()
        .get(&Key::Config)
        .ok_or(Error::NotInitialized)?;
    env.storage()
        .instance()
        .extend_ttl(TTL_THRESHOLD, TTL_EXTEND_TO);
    Ok(cfg)
}

fn load_batch(env: &Env, name: &String) -> Result<Batch, Error> {
    let key = Key::Batch(name.clone());
    let batch = env
        .storage()
        .persistent()
        .get(&key)
        .ok_or(Error::BatchNotFound)?;
    Ok(batch)
}

fn save_batch(env: &Env, name: &String, batch: &Batch) {
    let key = Key::Batch(name.clone());
    env.storage().persistent().set(&key, batch);
    env.storage()
        .persistent()
        .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND_TO);
}

fn require_signer(cfg: &Config, who: &Address) -> Result<(), Error> {
    who.require_auth();
    if !cfg.signers.contains(who) {
        return Err(Error::NotSigner);
    }
    Ok(())
}

fn total_of(amounts: &Vec<i128>) -> Result<i128, Error> {
    let mut total: i128 = 0;
    for a in amounts.iter() {
        total = total.checked_add(a).ok_or(Error::InvalidAmount)?;
    }
    Ok(total)
}

fn treasury_balance(env: &Env, cfg: &Config) -> i128 {
    token::Client::new(env, &cfg.token).balance(&env.current_contract_address())
}

#[contract]
pub struct PayrollContract;

#[contractimpl]
impl PayrollContract {
    /// Signers and quorum are fixed here. A quorum above the signer count would
    /// leave payroll permanently unexecutable, so it is refused up front.
    pub fn init(
        env: Env,
        creator: Address,
        token: Address,
        signers: Vec<Address>,
        quorum: u32,
    ) -> Result<(), Error> {
        if env.storage().instance().has(&Key::Config) {
            return Err(Error::AlreadyInitialized);
        }
        creator.require_auth();
        if signers.is_empty() || !signers.contains(&creator) {
            return Err(Error::InvalidSigners);
        }
        for i in 0..signers.len() {
            let s = signers.get(i).unwrap();
            for j in (i + 1)..signers.len() {
                if signers.get(j).unwrap() == s {
                    return Err(Error::DuplicateSigner);
                }
            }
        }
        if quorum == 0 || quorum > signers.len() {
            return Err(Error::InvalidQuorum);
        }

        env.storage().instance().set(
            &Key::Config,
            &Config {
                token,
                signers,
                quorum,
            },
        );
        env.storage()
            .instance()
            .extend_ttl(TTL_THRESHOLD, TTL_EXTEND_TO);
        Ok(())
    }

    pub fn deposit(env: Env, from: Address, amount: i128) -> Result<(), Error> {
        let cfg = config(&env)?;
        from.require_auth();
        if amount <= 0 {
            return Err(Error::InvalidAmount);
        }
        token::Client::new(&env, &cfg.token).transfer(
            &from,
            &env.current_contract_address(),
            &amount,
        );
        Deposited { from, amount }.publish(&env);
        Ok(())
    }

    /// The creator's approval is recorded in the same call, as on the EVM side.
    pub fn create_batch(
        env: Env,
        signer: Address,
        name: String,
        recipients: Vec<Address>,
        amounts: Vec<i128>,
    ) -> Result<(), Error> {
        let cfg = config(&env)?;
        require_signer(&cfg, &signer)?;
        if name.len() == 0 {
            return Err(Error::InvalidBatchName);
        }
        if env.storage().persistent().has(&Key::Batch(name.clone())) {
            return Err(Error::BatchAlreadyExists);
        }
        if recipients.len() != amounts.len() {
            return Err(Error::ArrayMismatch);
        }
        if recipients.is_empty() || recipients.len() > MAX_BATCH_SIZE {
            return Err(Error::InvalidBatchSize);
        }
        for a in amounts.iter() {
            if a <= 0 {
                return Err(Error::InvalidAmount);
            }
        }
        let total = total_of(&amounts)?;
        if treasury_balance(&env, &cfg) < total {
            return Err(Error::InsufficientBalance);
        }

        let now = env.ledger().timestamp();
        let expires_at = now + BATCH_LIFETIME_SECS;
        let mut approvals = Vec::new(&env);
        approvals.push_back(signer.clone());
        save_batch(
            &env,
            &name,
            &Batch {
                creator: signer.clone(),
                recipients,
                amounts,
                approvals,
                executed: false,
                cancelled: false,
                submitted_at: now,
                expires_at,
            },
        );

        let mut names: Vec<String> = env
            .storage()
            .persistent()
            .get(&Key::BatchNames)
            .unwrap_or(Vec::new(&env));
        names.push_back(name.clone());
        env.storage().persistent().set(&Key::BatchNames, &names);
        env.storage()
            .persistent()
            .extend_ttl(&Key::BatchNames, TTL_THRESHOLD, TTL_EXTEND_TO);

        BatchCreated {
            name: name.clone(),
            creator: signer.clone(),
            expires_at,
        }
        .publish(&env);
        BatchApproved { name, signer }.publish(&env);
        Ok(())
    }

    pub fn approve_batch(env: Env, signer: Address, name: String) -> Result<(), Error> {
        let cfg = config(&env)?;
        require_signer(&cfg, &signer)?;
        let mut b = load_batch(&env, &name)?;
        if b.executed {
            return Err(Error::AlreadyExecuted);
        }
        if b.cancelled {
            return Err(Error::AlreadyCancelled);
        }
        if env.ledger().timestamp() > b.expires_at {
            return Err(Error::BatchExpired);
        }
        if b.approvals.contains(&signer) {
            return Err(Error::AlreadyApproved);
        }
        b.approvals.push_back(signer.clone());
        save_batch(&env, &name, &b);
        BatchApproved { name, signer }.publish(&env);
        Ok(())
    }

    pub fn revoke_approval(env: Env, signer: Address, name: String) -> Result<(), Error> {
        let cfg = config(&env)?;
        require_signer(&cfg, &signer)?;
        let mut b = load_batch(&env, &name)?;
        if b.executed {
            return Err(Error::AlreadyExecuted);
        }
        if b.cancelled {
            return Err(Error::AlreadyCancelled);
        }
        if env.ledger().timestamp() > b.expires_at {
            return Err(Error::BatchExpired);
        }
        let idx = b
            .approvals
            .first_index_of(&signer)
            .ok_or(Error::NotApproved)?;
        b.approvals.remove(idx);
        save_batch(&env, &name, &b);
        BatchRevoked { name, signer }.publish(&env);
        Ok(())
    }

    /// Anyone can trigger this once quorum is met, so it takes no signature.
    /// Funds are not reserved at creation, so two batches can each pass the
    /// balance check against the same money. The balance is checked again here
    /// so the failure is explicit rather than a token error halfway through.
    pub fn execute_batch(env: Env, name: String) -> Result<(), Error> {
        let cfg = config(&env)?;
        let mut b = load_batch(&env, &name)?;
        if b.executed {
            return Err(Error::AlreadyExecuted);
        }
        if b.cancelled {
            return Err(Error::AlreadyCancelled);
        }
        if env.ledger().timestamp() > b.expires_at {
            return Err(Error::BatchExpired);
        }
        if b.approvals.len() < cfg.quorum {
            return Err(Error::InsufficientApprovals);
        }
        let total = total_of(&b.amounts)?;
        if treasury_balance(&env, &cfg) < total {
            return Err(Error::InsufficientBalance);
        }

        // Marked executed before any transfer goes out.
        b.executed = true;
        save_batch(&env, &name, &b);

        let me = env.current_contract_address();
        let client = token::Client::new(&env, &cfg.token);
        for i in 0..b.recipients.len() {
            client.transfer(&me, &b.recipients.get(i).unwrap(), &b.amounts.get(i).unwrap());
        }

        BatchExecuted { name, total }.publish(&env);
        Ok(())
    }

    /// Before expiry only a signer who approved may withdraw the batch. After
    /// expiry it is dead anyway, so any signer may close it out. Outsiders
    /// never can.
    pub fn cancel_batch(env: Env, signer: Address, name: String) -> Result<(), Error> {
        let cfg = config(&env)?;
        require_signer(&cfg, &signer)?;
        let mut b = load_batch(&env, &name)?;
        if b.executed {
            return Err(Error::AlreadyExecuted);
        }
        if b.cancelled {
            return Err(Error::AlreadyCancelled);
        }
        if env.ledger().timestamp() <= b.expires_at && !b.approvals.contains(&signer) {
            return Err(Error::NotApproved);
        }
        b.cancelled = true;
        save_batch(&env, &name, &b);
        BatchCancelled { name, signer }.publish(&env);
        Ok(())
    }

    pub fn get_batch(env: Env, name: String) -> Result<Batch, Error> {
        load_batch(&env, &name)
    }

    pub fn has_approved(env: Env, name: String, signer: Address) -> Result<bool, Error> {
        Ok(load_batch(&env, &name)?.approvals.contains(&signer))
    }

    pub fn approval_count(env: Env, name: String) -> Result<u32, Error> {
        Ok(load_batch(&env, &name)?.approvals.len())
    }

    pub fn is_executable(env: Env, name: String) -> Result<bool, Error> {
        let cfg = config(&env)?;
        let b = match load_batch(&env, &name) {
            Ok(b) => b,
            Err(_) => return Ok(false),
        };
        Ok(!b.executed
            && !b.cancelled
            && b.approvals.len() >= cfg.quorum
            && env.ledger().timestamp() <= b.expires_at)
    }

    pub fn batch_names(env: Env) -> Vec<String> {
        env.storage()
            .persistent()
            .get(&Key::BatchNames)
            .unwrap_or(Vec::new(&env))
    }

    pub fn signers(env: Env) -> Result<Vec<Address>, Error> {
        Ok(config(&env)?.signers)
    }

    pub fn quorum(env: Env) -> Result<u32, Error> {
        Ok(config(&env)?.quorum)
    }

    pub fn balance(env: Env) -> Result<i128, Error> {
        let cfg = config(&env)?;
        Ok(treasury_balance(&env, &cfg))
    }

    /// Decimals come from the token, never from a constant here.
    pub fn token_decimals(env: Env) -> Result<u32, Error> {
        let cfg = config(&env)?;
        Ok(token::Client::new(&env, &cfg.token).decimals())
    }
}

#[cfg(test)]
mod test;
