//! Signed URLs for attachments and the media proxy. The browser loads these with plain
//! <img>/<video> tags, which can't send a login token, so the link itself carries a signature.

use hmac::{Hmac, Mac};
use rand::RngCore;
use sha2::Sha256;
use sqlx::MySqlPool;

/// Load the instance secret, creating it on first start.
pub async fn load_secret(db: &MySqlPool) -> anyhow::Result<Vec<u8>> {
    let row: Option<(String,)> =
        sqlx::query_as("SELECT value FROM instance_settings WHERE name = 'url_signing_key'")
            .fetch_optional(db)
            .await?;
    if let Some((v,)) = row {
        return Ok(hex::decode(v)?);
    }
    let mut key = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut key);
    sqlx::query("INSERT IGNORE INTO instance_settings (name, value) VALUES ('url_signing_key', ?)")
        .bind(hex::encode(key))
        .execute(db)
        .await?;
    // Another process may have won the race; read back whatever is stored.
    let (v,): (String,) =
        sqlx::query_as("SELECT value FROM instance_settings WHERE name = 'url_signing_key'")
            .fetch_one(db)
            .await?;
    Ok(hex::decode(v)?)
}

pub fn sign(secret: &[u8], data: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("any key length works");
    mac.update(data.as_bytes());
    hex::encode(&mac.finalize().into_bytes()[..16])
}

pub fn verify(secret: &[u8], data: &str, sig: &str) -> bool {
    let Ok(given) = hex::decode(sig) else {
        return false;
    };
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("any key length works");
    mac.update(data.as_bytes());
    mac.verify_truncated_left(&given).is_ok() && given.len() == 16
}

#[cfg(test)]
mod tests {
    #[test]
    fn roundtrip() {
        let s = super::sign(b"key", "att:1");
        assert!(super::verify(b"key", "att:1", &s));
        assert!(!super::verify(b"key", "att:2", &s));
        assert!(!super::verify(b"other", "att:1", &s));
    }
}
