//! A player's pass as a node takes it (CONTRACT.md, "Player routes"): the
//! envelope from `Authorization: Kryoto-Pass <base64url(envelope JSON)>`,
//! checked offline with kryoto-depot against the directory's delegated keys.
//!
//! On top of depot's check, a node refuses a pass that runs longer than the
//! directory's `pass_days` (plus a day for clocks): a pass signed for a year
//! by a stolen key would otherwise outlive the key's delegation.

use kryoto_depot::nodes::{key_from_hex, Envelope, Pass};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    /// `Pass::id`: SHA-256 of the payload's bytes, hex. What the served report names it by.
    pub id: String,
    pub session: [u8; 32],
    pub guest: bool,
}

/// The pass in an `Authorization` header value. `Err` for one that is there but bad.
pub fn from_header(value: &str, keys: &[[u8; 32]], now: u64, pass_days: u64) -> Result<Taken, String> {
    let env = Pass::from_header(value).ok_or("not a pass")?;
    take(&env, keys, now, pass_days)
}

pub fn take(env: &Envelope, keys: &[[u8; 32]], now: u64, pass_days: u64) -> Result<Taken, String> {
    let pass = Pass::check(env, keys, now).map_err(|e| e.0)?;
    if pass.not_after > now + (pass_days.clamp(1, 60) + 1) * 86_400 {
        return Err("the pass runs longer than passes do".into());
    }
    let session = key_from_hex(&pass.session).ok_or("its session is not a key")?;
    let id = Pass::id(env).ok_or("its payload is not base64url")?;
    Ok(Taken { id, session, guest: pass.guest })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kryoto_depot::nodes::{build, public_key_of, DEV_DIRECTORY_SEED};

    #[test]
    fn a_pass_is_taken_offline_and_bounded() {
        let dk = public_key_of(&DEV_DIRECTORY_SEED).unwrap();
        let session = public_key_of(&[4; 32]).unwrap();
        let now = 1_800_000_000;
        let env = build::pass(&DEV_DIRECTORY_SEED, &session, now + 3 * 86_400);
        let header = Pass::header(&env);
        let t = from_header(&header, &[dk], now, 7).unwrap();
        assert_eq!(t.session, session);
        assert_eq!(t.id, Pass::id(&env).unwrap());
        assert!(from_header(&header, &[dk], now + 4 * 86_400, 7).is_err(), "expired");
        assert!(from_header(&header, &[public_key_of(&[5; 32]).unwrap()], now, 7).is_err(), "another key");
        let long = build::pass(&DEV_DIRECTORY_SEED, &session, now + 90 * 86_400);
        assert!(from_header(&Pass::header(&long), &[dk], now, 7).is_err(), "too long");
        assert!(from_header("Bearer x", &[dk], now, 7).is_err());
        let raw_json = format!("Kryoto-Pass {}", serde_json::to_string(&env).unwrap());
        assert!(from_header(&raw_json, &[dk], now, 7).is_err(), "only base64url, as the contract says");
    }
}
