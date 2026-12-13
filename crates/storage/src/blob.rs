// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// SPDX-FileCopyrightText: 2026 ayzek-studio contributors
use bytes::Bytes;
use object_store::path::Path as OsPath;
use object_store::signer::Signer;
use object_store::{ObjectStore, ObjectStoreExt, PutPayload};
use secrecy::{ExposeSecret, SecretString};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone)]
pub enum StorageConfig {
    Local {
        root: std::path::PathBuf,
    },
    S3 {
        endpoint: Option<String>,
        bucket: String,
        region: String,
        access_key: String,
        secret_key: SecretString,
        allow_http: bool,
    },
}

/// İçerik-adresli blob deposu (ADR-0006). Anahtar: `blobs/{sha[0..2]}/{sha}`.
#[derive(Clone)]
pub struct BlobStore {
    store: Arc<dyn ObjectStore>,
    s3: Option<Arc<object_store::aws::AmazonS3>>,
    sign_secret: SecretString,
}

#[derive(Debug, thiserror::Error)]
pub enum BlobError {
    #[error("depolama hatası: {0}")]
    Store(#[from] object_store::Error),
    #[error("yapılandırma: {0}")]
    Config(String),
}

pub fn blob_key(sha: &str) -> String {
    format!("blobs/{}/{}", &sha[..2], sha)
}

impl BlobStore {
    pub fn new(cfg: &StorageConfig, sign_secret: SecretString) -> Result<Self, BlobError> {
        match cfg {
            StorageConfig::Local { root } => {
                std::fs::create_dir_all(root).map_err(|e| BlobError::Config(e.to_string()))?;
                let fs = object_store::local::LocalFileSystem::new_with_prefix(root)?;
                Ok(BlobStore {
                    store: Arc::new(fs),
                    s3: None,
                    sign_secret,
                })
            }
            StorageConfig::S3 {
                endpoint,
                bucket,
                region,
                access_key,
                secret_key,
                allow_http,
            } => {
                let mut b = object_store::aws::AmazonS3Builder::new()
                    .with_bucket_name(bucket)
                    .with_region(region)
                    .with_access_key_id(access_key)
                    .with_secret_access_key(secret_key.expose_secret())
                    .with_allow_http(*allow_http);
                if let Some(ep) = endpoint {
                    b = b.with_endpoint(ep).with_virtual_hosted_style_request(false);
                }
                let s3 = Arc::new(b.build()?);
                Ok(BlobStore {
                    store: s3.clone(),
                    s3: Some(s3),
                    sign_secret,
                })
            }
        }
    }

    /// Bayt dizisini yazar (zaten varsa yazmaz). Dönen değer: yazıldı mı?
    pub async fn put(&self, sha: &str, data: Bytes) -> Result<bool, BlobError> {
        let path = OsPath::from(blob_key(sha));
        match self.store.head(&path).await {
            Ok(_) => return Ok(false),
            Err(object_store::Error::NotFound { .. }) => {}
            Err(e) => return Err(e.into()),
        }
        self.store.put(&path, PutPayload::from(data)).await?;
        Ok(true)
    }

    pub async fn get(&self, key: &str) -> Result<Bytes, BlobError> {
        Ok(self.store.get(&OsPath::from(key)).await?.bytes().await?)
    }

    pub async fn exists(&self, key: &str) -> Result<bool, BlobError> {
        match self.store.head(&OsPath::from(key)).await {
            Ok(_) => Ok(true),
            Err(object_store::Error::NotFound { .. }) => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    pub async fn delete(&self, key: &str) -> Result<(), BlobError> {
        match self.store.delete(&OsPath::from(key)).await {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    /// S3/MinIO ise imzalı doğrudan URL; yerel depoda `None` (API kendi imzalı uç noktasını sunar).
    pub async fn presigned_url(&self, key: &str, ttl: Duration) -> Option<String> {
        let s3 = self.s3.as_ref()?;
        s3.signed_url(http::Method::GET, &OsPath::from(key), ttl)
            .await
            .ok()
            .map(|u| u.to_string())
    }

    pub fn sign_secret(&self) -> &SecretString {
        &self.sign_secret
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn local_put_get_delete_dedupe() {
        let dir = tempfile::tempdir().unwrap();
        let s = BlobStore::new(
            &StorageConfig::Local {
                root: dir.path().to_path_buf(),
            },
            SecretString::from("x"),
        )
        .unwrap();
        let data = Bytes::from_static(b"hello world");
        let sha = ayzek_core::sha256_hex(&data);
        assert!(s.put(&sha, data.clone()).await.unwrap());
        assert!(
            !s.put(&sha, data.clone()).await.unwrap(),
            "ikinci yazma dedupe edilmeli"
        );
        assert_eq!(s.get(&blob_key(&sha)).await.unwrap(), data);
        s.delete(&blob_key(&sha)).await.unwrap();
        assert!(!s.exists(&blob_key(&sha)).await.unwrap());
        s.delete(&blob_key(&sha)).await.unwrap(); // idempotent
    }
}
