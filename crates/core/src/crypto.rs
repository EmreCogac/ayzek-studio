// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
//! Zarf şifreleme (AES-256-GCM) ve HMAC token yardımcıları (ADR-0009, ADR-0005).
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use hmac::{Hmac, Mac};
use rand::RngCore;
use secrecy::{ExposeSecret, SecretString};
use sha2::Sha256;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    #[error("ana anahtar geçersiz (32 bayt base64 bekleniyor)")]
    BadKey,
    #[error("şifre çözme başarısız")]
    Decrypt,
}

#[derive(Clone)]
pub struct MasterKey([u8; 32]);

impl std::fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MasterKey(***)")
    }
}

impl MasterKey {
    pub fn from_base64(s: &str) -> Result<Self, CryptoError> {
        let raw = STANDARD.decode(s.trim()).map_err(|_| CryptoError::BadKey)?;
        let arr: [u8; 32] = raw.try_into().map_err(|_| CryptoError::BadKey)?;
        Ok(MasterKey(arr))
    }

    /// Yalnızca testler/geliştirme için rastgele anahtar.
    pub fn random() -> Self {
        let mut k = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut k);
        MasterKey(k)
    }

    pub fn to_base64(&self) -> SecretString {
        SecretString::from(STANDARD.encode(self.0))
    }

    /// (şifreli metin, nonce)
    pub fn encrypt(&self, plaintext: &[u8], aad: &[u8]) -> (Vec<u8>, Vec<u8>) {
        let cipher = Aes256Gcm::new_from_slice(&self.0).expect("32 bayt anahtar");
        let mut nonce = [0u8; 12];
        rand::rngs::OsRng.fill_bytes(&mut nonce);
        let ct = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: plaintext,
                    aad,
                },
            )
            .expect("aes-gcm encrypt");
        (ct, nonce.to_vec())
    }

    pub fn decrypt(
        &self,
        ciphertext: &[u8],
        nonce: &[u8],
        aad: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        if nonce.len() != 12 {
            return Err(CryptoError::Decrypt);
        }
        let cipher = Aes256Gcm::new_from_slice(&self.0).map_err(|_| CryptoError::BadKey)?;
        cipher
            .decrypt(
                Nonce::from_slice(nonce),
                Payload {
                    msg: ciphertext,
                    aad,
                },
            )
            .map_err(|_| CryptoError::Decrypt)
    }
}

/// Webhook token'ı: `base64url(HMAC-SHA256(secret, job_id))` — durumsuz, job'a özel.
pub fn hook_token(secret: &SecretString, job_id: &Uuid) -> String {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(secret.expose_secret().as_bytes())
        .expect("hmac anahtarı");
    mac.update(b"hook:");
    mac.update(job_id.as_bytes());
    URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

/// Sabit zamanlı doğrulama.
pub fn verify_hook_token(secret: &SecretString, job_id: &Uuid, token: &str) -> bool {
    let Ok(given) = URL_SAFE_NO_PAD.decode(token) else {
        return false;
    };
    let mut mac = <HmacSha256 as Mac>::new_from_slice(secret.expose_secret().as_bytes())
        .expect("hmac anahtarı");
    mac.update(b"hook:");
    mac.update(job_id.as_bytes());
    mac.verify_slice(&given).is_ok()
}

/// Genel amaçlı HMAC imzası (imzalı URL'ler vb.), hex.
pub fn hmac_hex(secret: &SecretString, msg: &str) -> String {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(secret.expose_secret().as_bytes())
        .expect("hmac anahtarı");
    mac.update(msg.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

pub fn constant_time_eq(a: &str, b: &str) -> bool {
    use subtle::ConstantTimeEq;
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

/// Rastgele URL-güvenli sır (bayt sayısı kadar entropi).
pub fn random_token(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    rand::rngs::OsRng.fill_bytes(&mut b);
    URL_SAFE_NO_PAD.encode(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypt_roundtrip_and_aad_binding() {
        let k = MasterKey::random();
        let (ct, nonce) = k.encrypt(b"sk-secret", b"muapi|1");
        assert_ne!(ct, b"sk-secret");
        assert_eq!(k.decrypt(&ct, &nonce, b"muapi|1").unwrap(), b"sk-secret");
        assert!(
            k.decrypt(&ct, &nonce, b"fal|1").is_err(),
            "AAD değişince çözülmemeli"
        );
        assert!(MasterKey::random()
            .decrypt(&ct, &nonce, b"muapi|1")
            .is_err());
    }

    #[test]
    fn hook_token_is_per_job() {
        let s = SecretString::from("hook-secret");
        let a = Uuid::now_v7();
        let b = Uuid::now_v7();
        let t = hook_token(&s, &a);
        assert!(verify_hook_token(&s, &a, &t));
        assert!(!verify_hook_token(&s, &b, &t));
        assert!(!verify_hook_token(&s, &a, "garbage"));
        assert!(!verify_hook_token(&SecretString::from("other"), &a, &t));
    }

    #[test]
    fn bad_master_key_rejected() {
        assert!(MasterKey::from_base64("short").is_err());
        assert!(MasterKey::from_base64(MasterKey::random().to_base64().expose_secret()).is_ok());
    }
}
