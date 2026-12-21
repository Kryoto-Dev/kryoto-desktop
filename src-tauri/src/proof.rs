//! The moment of work kryo.to asks a new account, or one seen on many PCs,
//! for before it gives out a download (kryo.to docs/download-gate.md, "Proof
//! of work"). One solver for everything that is asked: a release's link
//! (phone.rs `mint_release`) and a community update's build (community_offer.rs
//! `Kryo::call`).

use sha2::{Digest, Sha256};

/// Where kryo.to hands out the challenge.
pub const CHALLENGE_PATH: &str = "/api/download/challenge";
/// The header the answer goes in.
pub const HEADER: &str = "x-kryo-pow";

/// kryo.to asking for (another) proof before it does something.
pub fn asked_for(status: u16, error: Option<&str>) -> bool {
    status == 403 && matches!(error, Some("pow_required" | "pow_invalid"))
}

/// The challenge kryo.to sent, solved off the async threads (about a million
/// hashes, a second or two), as the [`HEADER`] value.
pub async fn answer(challenge: &serde_json::Value) -> Result<String, String> {
    let nonce = challenge["nonce"].as_str().filter(|n| !n.is_empty()).ok_or("kryo.to sent no challenge.")?.to_string();
    // Past 32 bits it would take this PC hours: not something kryo.to asks.
    let bits = challenge["bits"].as_u64().filter(|b| *b <= 32).ok_or("kryo.to sent a challenge this app cannot answer.")? as u32;
    tauri::async_runtime::spawn_blocking(move || solve(&nonce, bits))
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "kryo.to sent a challenge this app cannot answer.".to_string())
}

/// `<nonce>.<counter>` whose SHA-256 starts with `bits` zero bits.
fn solve(nonce: &str, bits: u32) -> Option<String> {
    (0u64..1 << 36).map(|counter| format!("{nonce}.{counter}")).find(|candidate| leading_zero_bits(&Sha256::digest(candidate.as_bytes())) >= bits)
}

fn leading_zero_bits(hash: &[u8]) -> u32 {
    let mut bits = 0;
    for byte in hash {
        bits += byte.leading_zeros();
        if *byte != 0 {
            break;
        }
    }
    bits
}

/// Whether `proof` answers `nonce` with `bits` zero bits, as kryo.to checks it.
#[cfg(test)]
pub fn holds(proof: &str, nonce: &str, bits: u32) -> bool {
    proof.rsplit_once('.').is_some_and(|(n, counter)| n == nonce && !counter.is_empty() && counter.bytes().all(|b| b.is_ascii_digit()))
        && leading_zero_bits(&Sha256::digest(proof.as_bytes())) >= bits
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The proof kryo.to's download gate checks: SHA-256 of `<nonce>.<counter>`
    /// starting with `bits` zero bits (lib/download-gate.ts hasLeadingZeroBits).
    #[test]
    fn a_proof_of_work_has_the_zero_bits_asked_for() {
        assert_eq!(leading_zero_bits(&[0, 0, 0x0f, 0xff]), 20);
        assert_eq!(leading_zero_bits(&[0x80]), 0);
        assert_eq!(leading_zero_bits(&[0, 0x01]), 15);
        assert!(holds(&solve("payload.sig", 12).unwrap(), "payload.sig", 12));
        assert!(asked_for(403, Some("pow_required")) && asked_for(403, Some("pow_invalid")));
        assert!(!asked_for(403, Some("challenge_failed")) && !asked_for(403, None) && !asked_for(500, Some("pow_required")));
    }
}
