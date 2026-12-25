//! Registration and login share one Argon2id policy and one process-wide CPU/memory budget.
use argon2::{
    Algorithm, Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier, Version,
    password_hash::{Error as PhcError, SaltString},
};
use rand_core::{OsRng, RngCore};
use share_core::AppError;
use tokio::sync::Semaphore;
use zeroize::Zeroizing;

const MEMORY_KIB: u32 = 19 * 1024;
const PASSES: u32 = 2;
const LANES: u32 = 1;
const OUTPUT_LEN: usize = 32;
static HASH_SLOTS: Semaphore = Semaphore::const_new(4);
// A syntactically valid baseline PHC, unrelated to any account. Always discard its result.
pub(crate) const DUMMY_PHC: &str = "$argon2id$v=19$m=19456,t=2,p=1$c2hhcmUtZHVtbXktc2FsdA$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

fn crypto_failure() -> AppError {
    AppError::Internal("密码处理失败".into())
}

fn hash(secret: &[u8], params: Params) -> Result<Zeroizing<String>, AppError> {
    let mut salt = [0; 16];
    OsRng
        .try_fill_bytes(&mut salt)
        .map_err(|_| crypto_failure())?;
    let salt = SaltString::encode_b64(&salt).map_err(|_| crypto_failure())?;
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password(secret, &salt)
        .map(|phc| Zeroizing::new(phc.to_string()))
        .map_err(|_| crypto_failure())
}

pub(crate) async fn hash_password(
    secret: Zeroizing<String>,
) -> Result<Zeroizing<String>, AppError> {
    let slot = tokio::time::timeout(std::time::Duration::from_secs(5), HASH_SLOTS.acquire())
        .await
        .map_err(|_| AppError::Unavailable {
            code: "HASH_CAPACITY",
            message: "密码服务繁忙".into(),
            retryable: true,
        })?
        .map_err(|_| crypto_failure())?;
    tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let params = Params::new(MEMORY_KIB, PASSES, LANES, Some(OUTPUT_LEN))
            .map_err(|_| crypto_failure())?;
        hash(secret.as_bytes(), params)
    })
    .await
    .map_err(|_| crypto_failure())?
}

pub(crate) enum PasswordCheck {
    Invalid,
    Verified {
        replacement: Option<Zeroizing<String>>,
    },
}

pub(crate) async fn verify_password(secret: &str, phc: &str) -> Result<PasswordCheck, AppError> {
    let slot = tokio::time::timeout(std::time::Duration::from_secs(5), HASH_SLOTS.acquire())
        .await
        .map_err(|_| AppError::Unavailable {
            code: "HASH_CAPACITY",
            message: "密码服务繁忙".into(),
            retryable: true,
        })?
        .map_err(|_| crypto_failure())?;
    let secret = Zeroizing::new(secret.to_owned());
    let phc = Zeroizing::new(phc.to_owned());
    tokio::task::spawn_blocking(move || {
        let _slot = slot;
        let parsed = PasswordHash::new(&phc).map_err(|_| crypto_failure())?;
        match Argon2::default().verify_password(secret.as_bytes(), &parsed) {
            Err(PhcError::Password) => return Ok(PasswordCheck::Invalid),
            Err(_) => return Err(crypto_failure()),
            Ok(()) => {}
        }
        let old = Params::try_from(&parsed).map_err(|_| crypto_failure())?;
        let len = parsed.hash.as_ref().ok_or_else(crypto_failure)?.len();
        let upgrade = parsed.algorithm.as_str() != "argon2id"
            || parsed.version != Some(19)
            || old.m_cost() < MEMORY_KIB
            || old.t_cost() < PASSES
            || old.p_cost() < LANES
            || len < OUTPUT_LEN;
        let replacement = if upgrade {
            // An upgrade must not reduce any already-stronger cost or digest length.
            let params = Params::new(
                old.m_cost().max(MEMORY_KIB),
                old.t_cost().max(PASSES),
                old.p_cost().max(LANES),
                Some(len.max(OUTPUT_LEN)),
            )
            .map_err(|_| crypto_failure())?;
            Some(hash(secret.as_bytes(), params)?)
        } else {
            None
        };
        Ok(PasswordCheck::Verified { replacement })
    })
    .await
    .map_err(|_| crypto_failure())?
}
