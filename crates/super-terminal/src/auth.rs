//! Password handling: the password itself is never stored by the app or kept in a
//! cookie; a SHA-256 token derived from it is sent instead.

use sha2::{Digest, Sha256};

/// Cookie carrying the token.
pub const COOKIE: &str = "st_auth";
/// Cookie older releases used for the plain password; still accepted from older clients.
pub const LEGACY_COOKIE: &str = "password";
/// Prefix of a token stored in the database (vs. a plain password from older releases).
const STORED_PREFIX: &str = "sha256:";

/// The token for a password: hex SHA-256 of `super-terminal:<password>`.
pub fn token(password: &str) -> String {
    let digest = Sha256::digest(format!("super-terminal:{password}").as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// What the database keeps for a connection password.
pub fn stored(password: &str) -> String {
    format!("{STORED_PREFIX}{}", token(password))
}

/// Whether a stored value is already a token (vs. a plain password from an older release).
pub fn is_stored(value: &str) -> bool {
    value.starts_with(STORED_PREFIX)
}

/// The token for a stored value (a token, or a plain password from an older release).
pub fn token_from_stored(value: &str) -> String {
    match value.strip_prefix(STORED_PREFIX) {
        Some(token) => token.to_string(),
        None => token(value),
    }
}

/// Equal-time comparison, so the token can't be guessed byte by byte from timings.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens() {
        let t = token("secret");
        assert_eq!(t.len(), 64);
        assert_ne!(t, token("Secret"));
        assert!(is_stored(&stored("secret")));
        assert!(!is_stored("secret"));
        assert_eq!(token_from_stored(&stored("secret")), t);
        assert_eq!(token_from_stored("secret"), t);
    }
}
