#![no_std]
//! Capped payout mandate.
//!
//! A human owner approves one mandate: a token, an agent, a total cap, a
//! recipient list and an expiry. The agent can then pay listed recipients, and
//! nothing else. Funds stay in the owner's wallet until each payout, and the
//! token allowance set at init is a second cap enforced by the token itself.

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, token, Address, Env, Vec,
};

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum Error {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    BadCap = 3,
    BadExpiry = 4,
    BadAmount = 5,
    Expired = 6,
    Revoked = 7,
    RecipientNotAllowed = 8,
    CapExceeded = 9,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Mandate {
    pub owner: Address,
    pub agent: Address,
    pub token: Address,
    pub cap: i128,
    pub spent: i128,
    pub expiry: u64,
    pub revoked: bool,
    pub recipients: Vec<Address>,
}

#[contractevent]
pub struct Paid {
    #[topic]
    pub recipient: Address,
    pub amount: i128,
}

#[contracttype]
enum Key {
    Mandate,
}

fn load(env: &Env) -> Result<Mandate, Error> {
    env.storage()
        .instance()
        .get(&Key::Mandate)
        .ok_or(Error::NotInitialized)
}

fn save(env: &Env, m: &Mandate) {
    env.storage().instance().set(&Key::Mandate, m);
}

#[contract]
pub struct MandateContract;

#[contractimpl]
impl MandateContract {
    /// One signature from the owner sets the mandate and the token allowance.
    /// `expiry` is a unix timestamp. `allowance_until_ledger` is how long the
    /// token allowance lives, in ledgers, and must not be in the past.
    pub fn init(
        env: Env,
        owner: Address,
        agent: Address,
        token: Address,
        cap: i128,
        expiry: u64,
        recipients: Vec<Address>,
        allowance_until_ledger: u32,
    ) -> Result<(), Error> {
        if env.storage().instance().has(&Key::Mandate) {
            return Err(Error::AlreadyInitialized);
        }
        owner.require_auth();
        if cap <= 0 {
            return Err(Error::BadCap);
        }
        if expiry <= env.ledger().timestamp() {
            return Err(Error::BadExpiry);
        }

        let me = env.current_contract_address();
        token::Client::new(&env, &token).approve(&owner, &me, &cap, &allowance_until_ledger);

        save(
            &env,
            &Mandate {
                owner,
                agent,
                token,
                cap,
                spent: 0,
                expiry,
                revoked: false,
                recipients,
            },
        );
        Ok(())
    }

    /// The only path that moves funds. Checked in order: agent signature,
    /// revoked, expiry, recipient list, amount, cap.
    pub fn pay(env: Env, recipient: Address, amount: i128) -> Result<(), Error> {
        let mut m = load(&env)?;
        m.agent.require_auth();

        if m.revoked {
            return Err(Error::Revoked);
        }
        if env.ledger().timestamp() >= m.expiry {
            return Err(Error::Expired);
        }
        if !m.recipients.contains(&recipient) {
            return Err(Error::RecipientNotAllowed);
        }
        if amount <= 0 {
            return Err(Error::BadAmount);
        }
        let new_spent = m.spent.checked_add(amount).ok_or(Error::CapExceeded)?;
        if new_spent > m.cap {
            return Err(Error::CapExceeded);
        }

        // State is updated before the transfer. A failed transfer reverts all.
        m.spent = new_spent;
        save(&env, &m);

        let me = env.current_contract_address();
        token::Client::new(&env, &m.token).transfer_from(&me, &m.owner, &recipient, &amount);

        Paid { recipient, amount }.publish(&env);
        Ok(())
    }

    /// Owner can stop the agent at any time and zero the token allowance.
    pub fn revoke(env: Env) -> Result<(), Error> {
        let mut m = load(&env)?;
        m.owner.require_auth();
        m.revoked = true;
        save(&env, &m);

        let me = env.current_contract_address();
        let now = env.ledger().sequence();
        token::Client::new(&env, &m.token).approve(&m.owner, &me, &0, &now);
        Ok(())
    }

    pub fn mandate(env: Env) -> Result<Mandate, Error> {
        load(&env)
    }

    pub fn remaining(env: Env) -> Result<i128, Error> {
        let m = load(&env)?;
        Ok(m.cap - m.spent)
    }

    /// Decimals come from the token, never from a constant here.
    pub fn token_decimals(env: Env) -> Result<u32, Error> {
        let m = load(&env)?;
        Ok(token::Client::new(&env, &m.token).decimals())
    }
}

#[cfg(test)]
mod test;
