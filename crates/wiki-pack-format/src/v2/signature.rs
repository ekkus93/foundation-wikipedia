//! Publisher signatures embedded in `FWPACK02` packs (ADR 0012).
//!
//! Same keys and policy as ADR 0008, but the signature travels inside the
//! pack, so a pack copied from a card or drive keeps its publisher trust.
//! Each signature is Ed25519 over [`SIGNED_PREFIX`] and the SHA-256 of the
//! version-3 identity transcript, which commits to every object's path,
//! SHA-256 and length.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};

use super::container::Header;
use super::manifest::Manifest;
use crate::manifest::Origin;
use crate::signature::{is_date, key_id, SignatureError, TrustedKey};

/// Domain separation from v1 signature files and anything else.
pub const SIGNED_PREFIX: &[u8] = b"foundation-wikipedia/pack-signature/v2\0";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmbeddedSignature {
    pub key_id: [u8; 8],
    pub signature: [u8; 64],
}

/// Who a pack comes from, once its header is checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trust {
    /// Signed by a pinned, valid key of this publisher.
    Official {
        publisher: &'static str,
        key_id: [u8; 8],
    },
    /// A custom pack: integrity-checked, never shown as from a publisher.
    Custom,
}

fn message(digest: &[u8; 32]) -> Vec<u8> {
    let mut message = SIGNED_PREFIX.to_vec();
    message.extend_from_slice(digest);
    message
}

/// Sign an official pack's manifest (release tooling and tests).
pub fn sign(
    manifest: &Manifest,
    secret_key: &[u8; 32],
) -> Result<EmbeddedSignature, SignatureError> {
    if !matches!(manifest.origin, Origin::Official { .. }) {
        return Err(SignatureError::NotOfficial);
    }
    let transcript = manifest
        .identity_transcript()
        .map_err(|_| SignatureError::Manifest)?;
    let digest: [u8; 32] = {
        use sha2::{Digest, Sha256};
        Sha256::digest(&transcript).into()
    };
    let signing = SigningKey::from_bytes(secret_key);
    Ok(EmbeddedSignature {
        key_id: key_id(&signing.verifying_key().to_bytes()),
        signature: signing.sign(&message(&digest)).to_bytes(),
    })
}

fn verify_one(
    header: &Header,
    publisher: &str,
    signature: &EmbeddedSignature,
    keyring: &[TrustedKey],
) -> Result<&'static str, SignatureError> {
    let key = keyring
        .iter()
        .find(|key| key.key_id() == signature.key_id)
        .ok_or(SignatureError::UnknownKey)?;
    if key.revoked {
        return Err(SignatureError::RevokedKey);
    }
    if key.publisher != publisher {
        return Err(SignatureError::PublisherMismatch);
    }
    let snapshot = header.manifest.snapshot.as_str();
    let inside = is_date(snapshot)
        && is_date(key.valid_from)
        && snapshot >= key.valid_from
        && key
            .valid_until
            .is_none_or(|until| is_date(until) && snapshot <= until);
    if !inside {
        return Err(SignatureError::OutsideValidity);
    }
    VerifyingKey::from_bytes(&key.public_key)
        .map_err(|_| SignatureError::BadSignature)?
        .verify_strict(
            &message(&header.digest),
            &Signature::from_bytes(&signature.signature),
        )
        .map_err(|_| SignatureError::BadSignature)?;
    Ok(key.publisher)
}

/// Decide a pack's trust from its header alone. An official-origin pack
/// needs at least one valid signature by a pinned key of its publisher; a
/// custom pack must carry none (a signed custom pack is refused rather than
/// guessed at). Object bytes must still be verified against the manifest.
pub fn verify(header: &Header, keyring: &[TrustedKey]) -> Result<Trust, SignatureError> {
    match &header.manifest.origin {
        Origin::Custom { .. } => {
            if header.signatures.is_empty() {
                Ok(Trust::Custom)
            } else {
                Err(SignatureError::NotOfficial)
            }
        }
        Origin::Official { publisher } => {
            let mut first_error = SignatureError::Unsigned;
            for (index, signature) in header.signatures.iter().enumerate() {
                match verify_one(header, publisher, signature, keyring) {
                    Ok(publisher) => {
                        return Ok(Trust::Official {
                            publisher,
                            key_id: signature.key_id,
                        })
                    }
                    Err(error) if index == 0 => first_error = error,
                    Err(_) => {}
                }
            }
            Err(first_error)
        }
    }
}
