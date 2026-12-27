use argon2::{Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version};
use argon2::password_hash::{rand_core::OsRng, SaltString};
use chrono::Duration;

/// Current recommended Argon2id parameters (19 MiB, 2 iterations, 1 lane).
pub const ARGON2_M_COST: u32 = 19_456;
pub const ARGON2_T_COST: u32 = 2;
pub const ARGON2_P_COST: u32 = 1;

/// Constructs the configured Argon2id hasher for new passwords and legacy rehash checks.
pub fn argon2_hasher() -> Argon2<'static> {
    let params = Params::new(ARGON2_M_COST, ARGON2_T_COST, ARGON2_P_COST, None)
        .unwrap_or_else(|_| Params::default());
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

/// Hash a password with a fresh random salt using Argon2id.
pub fn hash_password(password: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut OsRng);
    argon2_hasher()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|_| "Password hashing failed".to_string())
}

/// Verify a password with the configured Argon2 hasher.
pub fn verify_password(password: &str, stored_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(stored_hash) else {
        return false;
    };
    argon2_hasher().verify_password(password.as_bytes(), &parsed).is_ok()
}

/// Returns true when a stored hash uses outdated Argon2 parameters/algorithm
/// and should be transparently re-hashed on the next successful login.
pub fn password_hash_needs_rehash(stored_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(stored_hash) else {
        return true;
    };
    if parsed.algorithm.as_str() != "argon2id" {
        return true;
    }
    let params = parsed.params;
    let mut m: Option<u32> = None;
    let mut t: Option<u32> = None;
    let mut p: Option<u32> = None;
    for (k, v) in params.iter() {
        match k.as_str() {
            "m" => m = v.as_str().parse::<u32>().ok(),
            "t" => t = v.as_str().parse::<u32>().ok(),
            "p" => p = v.as_str().parse::<u32>().ok(),
            _ => {}
        }
    }
    m != Some(ARGON2_M_COST) || t != Some(ARGON2_T_COST) || p != Some(ARGON2_P_COST)
}

/// Verify a password and, when the stored hash uses outdated parameters,
/// return a freshly hashed replacement alongside the successful verification.
pub fn verify_and_maybe_rehash(password: &str, stored_hash: &str) -> Option<(bool, Option<String>)> {
    let parsed = PasswordHash::new(stored_hash).ok()?;
    let ok = argon2_hasher().verify_password(password.as_bytes(), &parsed).is_ok();
    let needs = if ok && password_hash_needs_rehash(stored_hash) {
        hash_password(password).ok()
    } else {
        None
    };
    Some((ok, needs))
}

pub fn validate_password_strength(password: &str) -> Result<(), String> {
    if password.len() < 12 {
        return Err("Password must be at least 12 characters long".into());
    }
    let has_upper = password.chars().any(|c| c.is_uppercase());
    let has_lower = password.chars().any(|c| c.is_lowercase());
    let has_digit = password.chars().any(|c| c.is_numeric());
    let has_special = password.chars().any(|c| !c.is_alphanumeric());

    if !has_upper || !has_lower || !has_digit || !has_special {
        return Err("Password must contain uppercase, lowercase, numbers, and special characters".into());
    }
    Ok(())
}

/// Computes the login tarpit delay for a given number of failed attempts.
///
/// Brute-force protection schedule:
///   Attempts 1–5:  no delay (free window)
///   Attempt 6–8:   2^1 =    2 s
///   Attempt 9–11:  2^2 =    4 s
///   Attempt 12–14: 2^3 =    8 s
///   Attempt 15–17: 2^4 =   16 s
///   Attempt 18–20: 2^5 =   32 s
///   Attempt 21–23: 2^6 =   64 s
///   Attempt 24–26: 2^7 =  128 s
///   Attempt 27–29: 2^8 =  256 s
///   Attempt 30+:   2^9 =  512 s  (capped at 1 h = 3600 s)
///
/// The delay is applied **as actual sleep in the HTTP response** (tarpit),
/// and also stored as `locked_until` in the DB to persist across restarts.
pub fn get_login_delay(failed_attempts: u32) -> Duration {
    if failed_attempts < 6 {
        return Duration::zero();
    }
    // Exponent steps every 3 attempts starting at attempt 6
    let exponent = ((failed_attempts - 6) / 3) + 1;
    let exponent = exponent.min(12); // 2^12 = 4096, which is already above the 3600 cap; prevents pow overflow
    let secs = (2u64.pow(exponent)).min(3600) as i64;
    Duration::seconds(secs)
}

/// Maximum actual HTTP response delay applied to failed logins.
/// The progressive schedule in `get_login_delay` stays informative, but the
/// request handler caps the real sleep so attackers cannot pin server workers.
pub const MAX_LOGIN_DELAY_SECS: i64 = 3;

pub fn send_security_alert(user: &str, ip: &str, action: &str) {
    // Mock implementation — replace with real SMTP/webhook integration in production
    tracing::info!(
        "[SECURITY_ALERT] [EMAIL_MOCK] To: {}{} | Action: {} | Source IP: {}",
        user, "@fortenlog.io", action, crate::middleware::client_ip::mask_ip(ip)
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_login_delay_free_window() {
        for n in 0..=5 {
            assert_eq!(get_login_delay(n).num_seconds(), 0, "attempt {n} should have no delay");
        }
    }

    #[test]
    fn test_login_delay_exponential_steps() {
        assert_eq!(get_login_delay(6).num_seconds(), 2);
        assert_eq!(get_login_delay(7).num_seconds(), 2);
        assert_eq!(get_login_delay(8).num_seconds(), 2);
        assert_eq!(get_login_delay(9).num_seconds(), 4);
        assert_eq!(get_login_delay(11).num_seconds(), 4);
        assert_eq!(get_login_delay(12).num_seconds(), 8);
        assert_eq!(get_login_delay(15).num_seconds(), 16);
        assert_eq!(get_login_delay(18).num_seconds(), 32);
        assert_eq!(get_login_delay(21).num_seconds(), 64);
        assert_eq!(get_login_delay(24).num_seconds(), 128);
        assert_eq!(get_login_delay(27).num_seconds(), 256);
        assert_eq!(get_login_delay(30).num_seconds(), 512);
    }

    #[test]
    fn test_login_delay_cap() {
        // Very high attempt count must never exceed 1 hour
        assert!(get_login_delay(1000).num_seconds() <= 3600);
    }
}
