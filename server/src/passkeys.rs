//! Passkeys (WebAuthn): sign in with a fingerprint, face, device PIN or security key instead of a
//! password. A passkey already proves two things (the device, and you unlocking it), so it skips
//! the two-factor code.
//!
//! The server keeps only each passkey's public key. We ask for no attestation, so there are no
//! certificate chains to check: registration reads the new public key, and sign-in checks the
//! signature over the authenticator data and the browser's client data. Supported algorithms are
//! ES256 (almost every authenticator) and RS256 (some older Windows Hello setups).

use crate::auth::{verify_password, AuthUser};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::Json;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ciborium::Value as Cbor;
use rand::RngCore;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

const ES256: i64 = -7;
const RS256: i64 = -257;
const CHALLENGE_TTL: Duration = Duration::from_secs(300);
const MAX_PENDING: usize = 10_000;
const MAX_PASSKEYS: i64 = 10;

struct Pending {
    challenge: Vec<u8>,
    /// Set when adding a passkey to an account; None for sign-in.
    user_id: Option<u64>,
    expires: Instant,
}

static PENDING: LazyLock<Mutex<HashMap<String, Pending>>> = LazyLock::new(Default::default);

fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn unb64(s: &str) -> ApiResult<Vec<u8>> {
    URL_SAFE_NO_PAD
        .decode(s.trim_end_matches('='))
        .map_err(|_| ApiError::bad("The passkey response isn't valid."))
}

fn new_challenge(user_id: Option<u64>) -> ApiResult<(String, Vec<u8>)> {
    let mut challenge = vec![0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut challenge);
    let mut idb = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut idb);
    let id = hex::encode(idb);
    let now = Instant::now();
    let mut map = PENDING.lock().unwrap();
    map.retain(|_, p| p.expires > now);
    if map.len() >= MAX_PENDING {
        return Err(ApiError::TooMany {
            message: "Too many passkey requests right now. Try again in a minute.".into(),
            retry_after: 60,
        });
    }
    map.insert(
        id.clone(),
        Pending {
            challenge: challenge.clone(),
            user_id,
            expires: now + CHALLENGE_TTL,
        },
    );
    Ok((id, challenge))
}

/// Take a pending challenge (each one works once).
fn take_challenge(id: &str, user_id: Option<u64>) -> ApiResult<Vec<u8>> {
    let p = PENDING.lock().unwrap().remove(id);
    match p {
        Some(p) if p.expires > Instant::now() && p.user_id == user_id => Ok(p.challenge),
        _ => Err(ApiError::bad(
            "That passkey request expired. Please try again.",
        )),
    }
}

/// The relying party id: the site's host name, unless set in the config.
pub fn rp_id(state: &AppState) -> String {
    if !state.cfg.server.passkey_rp_id.is_empty() {
        return state.cfg.server.passkey_rp_id.clone();
    }
    host_of(&state.cfg.server.public_url).unwrap_or_else(|| "localhost".into())
}

fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let host_port = rest.split(['/', '?', '#']).next()?;
    let host = if host_port.starts_with('[') {
        host_port.split(']').next()?.trim_start_matches('[')
    } else {
        host_port.split(':').next()?
    };
    (!host.is_empty()).then(|| host.to_lowercase())
}

fn origin_of(url: &str) -> String {
    let url = url.trim_end_matches('/');
    match url.split_once("://") {
        Some((scheme, rest)) => format!(
            "{}://{}",
            scheme.to_lowercase(),
            rest.split(['/', '?', '#']).next().unwrap_or("").to_lowercase()
        ),
        None => url.to_lowercase(),
    }
}

fn allowed_origins(state: &AppState) -> Vec<String> {
    let mut v = vec![origin_of(&state.cfg.server.public_url)];
    v.extend(state.cfg.server.passkey_origins.iter().map(|o| origin_of(o)));
    v
}

/// Check the browser's client data: right ceremony, our challenge, our site.
fn check_client_data(
    raw: &[u8],
    kind: &str,
    challenge: &[u8],
    origins: &[String],
) -> ApiResult<()> {
    let cd: Value = serde_json::from_slice(raw)
        .map_err(|_| ApiError::bad("The passkey response isn't valid."))?;
    if cd["type"].as_str() != Some(kind) {
        return Err(ApiError::bad("The passkey response isn't valid."));
    }
    let got = cd["challenge"].as_str().map(unb64).transpose()?;
    if got.as_deref() != Some(challenge) {
        return Err(ApiError::bad(
            "That passkey request expired. Please try again.",
        ));
    }
    let origin = cd["origin"].as_str().map(origin_of).unwrap_or_default();
    if !origins.contains(&origin) {
        tracing::warn!(%origin, "passkey from an unexpected origin; check server.public_url");
        return Err(ApiError::bad(
            "This passkey was made for a different site.",
        ));
    }
    Ok(())
}

#[derive(Debug)]
struct AuthData {
    rp_id_hash: [u8; 32],
    flags: u8,
    sign_count: u32,
    /// (credential id, COSE public key) when a passkey is being created.
    credential: Option<(Vec<u8>, Vec<u8>)>,
}

const FLAG_UP: u8 = 0x01;
const FLAG_UV: u8 = 0x04;
const FLAG_AT: u8 = 0x40;

fn parse_auth_data(d: &[u8]) -> ApiResult<AuthData> {
    let bad = || ApiError::bad("The passkey response isn't valid.");
    if d.len() < 37 {
        return Err(bad());
    }
    let mut rp_id_hash = [0u8; 32];
    rp_id_hash.copy_from_slice(&d[..32]);
    let flags = d[32];
    let sign_count = u32::from_be_bytes([d[33], d[34], d[35], d[36]]);
    let mut credential = None;
    if flags & FLAG_AT != 0 {
        // aaguid (16), credential id length (2), credential id, COSE key.
        let rest = d.get(37..).ok_or_else(bad)?;
        if rest.len() < 18 {
            return Err(bad());
        }
        let len = u16::from_be_bytes([rest[16], rest[17]]) as usize;
        let cred_id = rest.get(18..18 + len).ok_or_else(bad)?.to_vec();
        let key_bytes = &rest[18 + len..];
        // The key is one CBOR item; extensions may follow it.
        let mut cur = std::io::Cursor::new(key_bytes);
        let _: Cbor = ciborium::de::from_reader(&mut cur).map_err(|_| bad())?;
        let used = cur.position() as usize;
        credential = Some((cred_id, key_bytes[..used].to_vec()));
    }
    Ok(AuthData {
        rp_id_hash,
        flags,
        sign_count,
        credential,
    })
}

fn cose_get<'a>(map: &'a [(Cbor, Cbor)], key: i64) -> Option<&'a Cbor> {
    map.iter()
        .find(|(k, _)| k.as_integer().and_then(|i| i64::try_from(i).ok()) == Some(key))
        .map(|(_, v)| v)
}

fn cose_int(map: &[(Cbor, Cbor)], key: i64) -> Option<i64> {
    cose_get(map, key)?
        .as_integer()
        .and_then(|i| i64::try_from(i).ok())
}

fn cose_bytes(map: &[(Cbor, Cbor)], key: i64) -> Option<&Vec<u8>> {
    cose_get(map, key)?.as_bytes()
}

/// Read a COSE key and return its algorithm, if we support it.
fn cose_alg(cose: &[u8]) -> ApiResult<i64> {
    let v: Cbor = ciborium::de::from_reader(cose)
        .map_err(|_| ApiError::bad("The passkey's key isn't valid."))?;
    let map = v
        .as_map()
        .ok_or_else(|| ApiError::bad("The passkey's key isn't valid."))?;
    let alg = cose_int(map, 3).unwrap_or(0);
    // Make sure the key itself parses before saving it.
    verify_with_key(cose, b"", &[]).map(|_| ()).or_else(|e| match e {
        KeyError::BadSignature => Ok(()),
        KeyError::Unsupported => Err(ApiError::bad(
            "This kind of passkey isn't supported yet. Try another device or password manager.",
        )),
        KeyError::Invalid => Err(ApiError::bad("The passkey's key isn't valid.")),
    })?;
    Ok(alg)
}

#[derive(Debug)]
enum KeyError {
    Unsupported,
    Invalid,
    BadSignature,
}

fn verify_with_key(cose: &[u8], msg: &[u8], sig: &[u8]) -> Result<(), KeyError> {
    let v: Cbor = ciborium::de::from_reader(cose).map_err(|_| KeyError::Invalid)?;
    let map = v.as_map().ok_or(KeyError::Invalid)?;
    match (cose_int(map, 1), cose_int(map, 3)) {
        // kty 2 = EC2, crv 1 = P-256
        (Some(2), Some(ES256)) => {
            use p256::ecdsa::signature::Verifier;
            if cose_int(map, -1) != Some(1) {
                return Err(KeyError::Unsupported);
            }
            let x = cose_bytes(map, -2).ok_or(KeyError::Invalid)?;
            let y = cose_bytes(map, -3).ok_or(KeyError::Invalid)?;
            if x.len() != 32 || y.len() != 32 {
                return Err(KeyError::Invalid);
            }
            let point = p256::EncodedPoint::from_affine_coordinates(
                p256::FieldBytes::from_slice(x),
                p256::FieldBytes::from_slice(y),
                false,
            );
            let key = p256::ecdsa::VerifyingKey::from_encoded_point(&point)
                .map_err(|_| KeyError::Invalid)?;
            let sig = p256::ecdsa::Signature::from_der(sig).map_err(|_| KeyError::BadSignature)?;
            key.verify(msg, &sig).map_err(|_| KeyError::BadSignature)
        }
        // kty 3 = RSA
        (Some(3), Some(RS256)) => {
            use rsa::signature::Verifier;
            let n = cose_bytes(map, -1).ok_or(KeyError::Invalid)?;
            let e = cose_bytes(map, -2).ok_or(KeyError::Invalid)?;
            let key = rsa::RsaPublicKey::new(
                rsa::BigUint::from_bytes_be(n),
                rsa::BigUint::from_bytes_be(e),
            )
            .map_err(|_| KeyError::Invalid)?;
            let vk = rsa::pkcs1v15::VerifyingKey::<Sha256>::new(key);
            let sig =
                rsa::pkcs1v15::Signature::try_from(sig).map_err(|_| KeyError::BadSignature)?;
            vk.verify(msg, &sig).map_err(|_| KeyError::BadSignature)
        }
        _ => Err(KeyError::Unsupported),
    }
}

// ---------- Adding a passkey to your account ----------

#[derive(Deserialize)]
pub struct StartAdd {
    /// Your password, so a stolen session can't quietly add its own passkey.
    #[serde(default)]
    password: String,
}

/// POST /users/@me/passkeys/options: options for navigator.credentials.create().
pub async fn add_options(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<StartAdd>,
) -> ApiResult<Json<Value>> {
    let (hash,): (String,) = sqlx::query_as("SELECT password_hash FROM users WHERE id = ?")
        .bind(user.id)
        .fetch_one(&state.db)
        .await?;
    if !verify_password(&body.password, &hash) {
        return Err(ApiError::bad("That password isn't right."));
    }
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM passkeys WHERE user_id = ?")
        .bind(user.id)
        .fetch_one(&state.db)
        .await?;
    if count >= MAX_PASSKEYS {
        return Err(ApiError::bad(format!(
            "You can have up to {MAX_PASSKEYS} passkeys. Remove one first."
        )));
    }
    let existing: Vec<(Vec<u8>,)> =
        sqlx::query_as("SELECT credential_id FROM passkeys WHERE user_id = ?")
            .bind(user.id)
            .fetch_all(&state.db)
            .await?;
    let me = crate::models::load_user(&state.db, user.id)
        .await?
        .ok_or(ApiError::Unauthorized)?;
    let (challenge_id, challenge) = new_challenge(Some(user.id))?;
    Ok(Json(json!({
        "challenge_id": challenge_id,
        "public_key": {
            "challenge": b64(&challenge),
            "rp": { "id": rp_id(&state), "name": state.cfg.server.instance_name },
            "user": {
                "id": b64(user.id.to_string().as_bytes()),
                "name": me.username,
                "displayName": me.display_name.unwrap_or(me.username.clone()),
            },
            "pubKeyCredParams": [{ "type": "public-key", "alg": ES256 }, { "type": "public-key", "alg": RS256 }],
            "timeout": CHALLENGE_TTL.as_millis() as u64,
            "attestation": "none",
            "authenticatorSelection": { "residentKey": "required", "requireResidentKey": true, "userVerification": "required" },
            "excludeCredentials": existing.iter().map(|(c,)| json!({ "type": "public-key", "id": b64(c) })).collect::<Vec<_>>(),
        },
    })))
}

#[derive(Deserialize)]
pub struct Credential {
    /// base64url credential id.
    id: String,
    response: CredentialResponse,
}

#[derive(Deserialize)]
pub struct CredentialResponse {
    #[serde(rename = "clientDataJSON")]
    client_data_json: String,
    #[serde(rename = "attestationObject")]
    attestation_object: Option<String>,
    #[serde(rename = "authenticatorData")]
    authenticator_data: Option<String>,
    signature: Option<String>,
}

#[derive(Deserialize)]
pub struct FinishAdd {
    challenge_id: String,
    name: Option<String>,
    credential: Credential,
}

fn passkey_json(id: u64, name: &str, created: chrono::DateTime<chrono::Utc>, last: Option<chrono::DateTime<chrono::Utc>>) -> Value {
    json!({ "id": id.to_string(), "name": name, "created_at": created, "last_used_at": last })
}

/// POST /users/@me/passkeys: save the passkey the browser just made.
pub async fn add(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<FinishAdd>,
) -> ApiResult<Json<Value>> {
    let challenge = take_challenge(&body.challenge_id, Some(user.id))?;
    let r = &body.credential.response;
    let client_data = unb64(&r.client_data_json)?;
    check_client_data(&client_data, "webauthn.create", &challenge, &allowed_origins(&state))?;
    let att = unb64(r.attestation_object.as_deref().unwrap_or_default())?;
    let att: Cbor = ciborium::de::from_reader(att.as_slice())
        .map_err(|_| ApiError::bad("The passkey response isn't valid."))?;
    let auth_data = att
        .as_map()
        .and_then(|m| {
            m.iter()
                .find(|(k, _)| k.as_text() == Some("authData"))
                .and_then(|(_, v)| v.as_bytes())
        })
        .ok_or_else(|| ApiError::bad("The passkey response isn't valid."))?;
    let ad = parse_auth_data(auth_data)?;
    if ad.rp_id_hash[..] != Sha256::digest(rp_id(&state).as_bytes())[..] {
        return Err(ApiError::bad("This passkey was made for a different site."));
    }
    if ad.flags & FLAG_UP == 0 || ad.flags & FLAG_UV == 0 {
        return Err(ApiError::bad(
            "Your device didn't confirm it was you. Try again and unlock it when asked.",
        ));
    }
    let (cred_id, cose) = ad
        .credential
        .ok_or_else(|| ApiError::bad("The passkey response isn't valid."))?;
    if cred_id != unb64(&body.credential.id)? {
        return Err(ApiError::bad("The passkey response isn't valid."));
    }
    let alg = cose_alg(&cose)?;
    let name: String = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Passkey")
        .chars()
        .take(64)
        .collect();
    let id = state.id();
    let res = sqlx::query(
        "INSERT INTO passkeys (id, user_id, credential_id, public_key, alg, sign_count, name) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id)
    .bind(user.id)
    .bind(&cred_id)
    .bind(&cose)
    .bind(alg)
    .bind(ad.sign_count)
    .bind(&name)
    .execute(&state.db)
    .await;
    if let Err(sqlx::Error::Database(e)) = &res {
        if e.is_unique_violation() {
            return Err(ApiError::Conflict("That passkey is already saved.".into()));
        }
    }
    res?;
    Ok(Json(passkey_json(id, &name, chrono::Utc::now(), None)))
}

/// GET /users/@me/passkeys
pub async fn list(State(state): State<AppState>, user: AuthUser) -> ApiResult<Json<Vec<Value>>> {
    #[allow(clippy::type_complexity)]
    let rows: Vec<(u64, String, chrono::DateTime<chrono::Utc>, Option<chrono::DateTime<chrono::Utc>>)> =
        sqlx::query_as("SELECT id, name, created_at, last_used_at FROM passkeys WHERE user_id = ? ORDER BY created_at")
            .bind(user.id)
            .fetch_all(&state.db)
            .await?;
    Ok(Json(
        rows.into_iter()
            .map(|(id, name, c, l)| passkey_json(id, &name, c, l))
            .collect(),
    ))
}

/// DELETE /users/@me/passkeys/{id}
pub async fn remove(
    State(state): State<AppState>,
    user: AuthUser,
    Path(passkey_id): Path<String>,
) -> ApiResult<Json<Value>> {
    let pid = crate::routes::id(&passkey_id)?;
    let res = sqlx::query("DELETE FROM passkeys WHERE id = ? AND user_id = ?")
        .bind(pid)
        .bind(user.id)
        .execute(&state.db)
        .await?;
    if res.rows_affected() == 0 {
        return Err(ApiError::NotFound("Passkey"));
    }
    Ok(Json(json!({ "ok": true })))
}

// ---------- Signing in ----------

/// POST /auth/passkeys/options: options for navigator.credentials.get(). No username needed:
/// the browser shows the passkeys it has for this site.
pub async fn login_options(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let (challenge_id, challenge) = new_challenge(None)?;
    Ok(Json(json!({
        "challenge_id": challenge_id,
        "public_key": {
            "challenge": b64(&challenge),
            "rpId": rp_id(&state),
            "timeout": CHALLENGE_TTL.as_millis() as u64,
            "userVerification": "required",
            "allowCredentials": [],
        },
    })))
}

#[derive(Deserialize)]
pub struct FinishLogin {
    challenge_id: String,
    credential: Credential,
}

/// POST /auth/passkeys/login: check the signature and start a session.
pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<FinishLogin>,
) -> ApiResult<Json<Value>> {
    let challenge = take_challenge(&body.challenge_id, None)?;
    let cred_id = unb64(&body.credential.id)?;
    #[allow(clippy::type_complexity)]
    let row: Option<(u64, u64, Vec<u8>, u64, bool, Option<chrono::DateTime<chrono::Utc>>)> = sqlx::query_as(
        "SELECT p.id, p.user_id, p.public_key, p.sign_count, u.banned, u.suspended_until FROM passkeys p JOIN users u ON u.id = p.user_id WHERE p.credential_id = ?",
    )
    .bind(&cred_id)
    .fetch_optional(&state.db)
    .await?;
    let Some((pid, user_id, cose, stored_count, banned, suspended_until)) = row else {
        return Err(ApiError::bad(
            "That passkey isn't saved to any account here. Log in with your password, then add it in Settings.",
        ));
    };
    let r = &body.credential.response;
    let client_data = unb64(&r.client_data_json)?;
    check_client_data(&client_data, "webauthn.get", &challenge, &allowed_origins(&state))?;
    let auth_data = unb64(r.authenticator_data.as_deref().unwrap_or_default())?;
    let ad = parse_auth_data(&auth_data)?;
    if ad.rp_id_hash[..] != Sha256::digest(rp_id(&state).as_bytes())[..] {
        return Err(ApiError::bad("This passkey was made for a different site."));
    }
    if ad.flags & FLAG_UP == 0 || ad.flags & FLAG_UV == 0 {
        return Err(ApiError::bad(
            "Your device didn't confirm it was you. Try again and unlock it when asked.",
        ));
    }
    let sig = unb64(r.signature.as_deref().unwrap_or_default())?;
    let mut msg = auth_data.clone();
    msg.extend_from_slice(&Sha256::digest(&client_data));
    if verify_with_key(&cose, &msg, &sig).is_err() {
        return Err(ApiError::bad("That passkey couldn't be verified."));
    }
    // A counter that goes backwards means the passkey may have been copied.
    let count = ad.sign_count as u64;
    if count != 0 && stored_count != 0 && count <= stored_count {
        tracing::warn!(user_id, "passkey sign count went backwards; refusing");
        return Err(ApiError::bad(
            "That passkey couldn't be verified. Remove it in Settings and add it again.",
        ));
    }
    crate::auth::check_standing(banned, suspended_until)?;
    sqlx::query("UPDATE passkeys SET sign_count = ?, last_used_at = CURRENT_TIMESTAMP(3) WHERE id = ?")
        .bind(count)
        .bind(pid)
        .execute(&state.db)
        .await?;
    let token = crate::routes::auth::start_session(&state, user_id, &headers).await?;
    let me = crate::models::load_me(&state.db, user_id).await?;
    Ok(Json(json!({ "token": token, "user": me })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::{signature::Signer, SigningKey};

    fn cose_es256(key: &SigningKey) -> Vec<u8> {
        let p = key.verifying_key().to_encoded_point(false);
        let map = Cbor::Map(vec![
            (Cbor::from(1), Cbor::from(2)),
            (Cbor::from(3), Cbor::from(-7)),
            (Cbor::from(-1), Cbor::from(1)),
            (Cbor::from(-2), Cbor::Bytes(p.x().unwrap().to_vec())),
            (Cbor::from(-3), Cbor::Bytes(p.y().unwrap().to_vec())),
        ]);
        let mut out = Vec::new();
        ciborium::ser::into_writer(&map, &mut out).unwrap();
        out
    }

    #[test]
    fn es256_signatures() {
        let key = SigningKey::random(&mut rand::rngs::OsRng);
        let cose = cose_es256(&key);
        assert_eq!(cose_alg(&cose).unwrap(), ES256);
        let sig: p256::ecdsa::Signature = key.sign(b"hello");
        let der = sig.to_der();
        assert!(verify_with_key(&cose, b"hello", der.as_bytes()).is_ok());
        assert!(verify_with_key(&cose, b"hullo", der.as_bytes()).is_err());
    }

    #[test]
    fn auth_data_with_credential_and_extensions() {
        let key = SigningKey::random(&mut rand::rngs::OsRng);
        let cose = cose_es256(&key);
        let mut d = Sha256::digest(b"chat.example.com").to_vec();
        d.push(FLAG_UP | FLAG_UV | FLAG_AT | 0x80);
        d.extend_from_slice(&7u32.to_be_bytes());
        d.extend_from_slice(&[0u8; 16]);
        d.extend_from_slice(&3u16.to_be_bytes());
        d.extend_from_slice(&[9, 8, 7]);
        d.extend_from_slice(&cose);
        d.extend_from_slice(&[0xa0]); // an empty extensions map after the key
        let ad = parse_auth_data(&d).unwrap();
        assert_eq!(ad.sign_count, 7);
        let (id, k) = ad.credential.unwrap();
        assert_eq!(id, vec![9, 8, 7]);
        assert_eq!(k, cose);
    }

    #[test]
    fn origins_and_hosts() {
        assert_eq!(host_of("https://Chat.Example.com:8443/app").as_deref(), Some("chat.example.com"));
        assert_eq!(host_of("http://localhost:3000").as_deref(), Some("localhost"));
        assert_eq!(origin_of("https://chat.example.com/"), "https://chat.example.com");
        assert_eq!(origin_of("http://localhost:3000/login"), "http://localhost:3000");
    }

    #[test]
    fn client_data_checks() {
        let ch = b"challenge-bytes";
        let origins = vec!["https://chat.example.com".to_string()];
        let cd = |t: &str, c: &[u8], o: &str| {
            serde_json::to_vec(&json!({ "type": t, "challenge": b64(c), "origin": o })).unwrap()
        };
        assert!(check_client_data(&cd("webauthn.get", ch, "https://chat.example.com"), "webauthn.get", ch, &origins).is_ok());
        assert!(check_client_data(&cd("webauthn.create", ch, "https://chat.example.com"), "webauthn.get", ch, &origins).is_err());
        assert!(check_client_data(&cd("webauthn.get", b"other", "https://chat.example.com"), "webauthn.get", ch, &origins).is_err());
        assert!(check_client_data(&cd("webauthn.get", ch, "https://evil.example"), "webauthn.get", ch, &origins).is_err());
    }
}
