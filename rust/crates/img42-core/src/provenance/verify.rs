//! Hashing (always available) and COSE signature verification (feature `c2pa-verify`: pure-Rust ECDSA P-256/384/521,
//! RSASSA-PSS and Ed25519 from RustCrypto/dalek). Builds without the feature report signatures as not checked.
use super::der::Certificate;
use sha2::Digest;

#[cfg_attr(not(feature = "c2pa-verify"), allow(dead_code))]
pub enum Check {
    Valid,
    Invalid(String),
    /// Could not be checked by this reader or build.
    Unsupported(String),
}

/// The SHA-2 hash of `data` without the sorted, non-overlapping `(start, length)` ranges.
pub fn digest(alg: &str, data: &[u8], exclusions: &[(usize, usize)]) -> Option<Vec<u8>> {
    fn run<D: Digest>(data: &[u8], exclusions: &[(usize, usize)]) -> Vec<u8> {
        let mut h = D::new();
        let mut at = 0;
        for &(start, length) in exclusions {
            let start = start.clamp(at, data.len());
            h.update(&data[at..start]);
            at = start.saturating_add(length).min(data.len());
        }
        h.update(&data[at..]);
        h.finalize().to_vec()
    }
    Some(match alg {
        "sha256" => run::<sha2::Sha256>(data, exclusions),
        "sha384" => run::<sha2::Sha384>(data, exclusions),
        "sha512" => run::<sha2::Sha512>(data, exclusions),
        _ => return None,
    })
}

#[cfg(not(feature = "c2pa-verify"))]
pub fn signature(_alg: i128, _certificate: &Certificate, _message: &[u8], _signature: &[u8]) -> Check {
    Check::Unsupported("Signature verification is not included in this build".into())
}

#[cfg(feature = "c2pa-verify")]
pub fn signature(alg: i128, certificate: &Certificate, message: &[u8], signature: &[u8]) -> Check {
    use super::der::{OID_EC_PUBLIC_KEY, OID_ED25519, OID_P256, OID_P384, OID_P521, OID_RSA, OID_RSA_PSS};
    let ec = |curve: &[u8]| certificate.key_algorithm == OID_EC_PUBLIC_KEY && certificate.key_curve == curve;
    let rsa = certificate.key_algorithm == OID_RSA || certificate.key_algorithm == OID_RSA_PSS;
    let result: Result<bool, &str> = match alg {
        -7 if ec(OID_P256) => ecdsa::p256(&certificate.key, message, signature),
        -35 if ec(OID_P384) => ecdsa::p384(&certificate.key, message, signature),
        -36 if ec(OID_P521) => ecdsa::p521(&certificate.key, message, signature),
        -37 if rsa => pss::<sha2::Sha256>(&certificate.key, message, signature),
        -38 if rsa => pss::<sha2::Sha384>(&certificate.key, message, signature),
        -39 if rsa => pss::<sha2::Sha512>(&certificate.key, message, signature),
        -8 if certificate.key_algorithm == OID_ED25519 => ed25519(&certificate.key, message, signature),
        -7 | -35 | -36 | -37 | -38 | -39 | -8 => Err("The certificate key does not match the signature algorithm"),
        _ => return Check::Unsupported(format!("Unsupported signature algorithm {alg}")),
    };
    match result {
        Ok(true) => Check::Valid,
        Ok(false) => Check::Invalid("The signature does not match the claim (the credentials were altered)".into()),
        Err(reason) => Check::Invalid(reason.into()),
    }
}

#[cfg(feature = "c2pa-verify")]
mod ecdsa {
    use p256::ecdsa::signature::Verifier;
    const BAD_KEY: &str = "The certificate's public key is unreadable";

    macro_rules! curve {
        ($name:ident, $krate:ident) => {
            pub fn $name(key: &[u8], message: &[u8], signature: &[u8]) -> Result<bool, &'static str> {
                let key = $krate::ecdsa::VerifyingKey::from_sec1_bytes(key).map_err(|_| BAD_KEY)?;
                // COSE uses the fixed-size r‖s form; accept DER as some signers emit it.
                let sig = $krate::ecdsa::Signature::from_slice(signature)
                    .or_else(|_| $krate::ecdsa::DerSignature::try_from(signature).and_then(|d| $krate::ecdsa::Signature::try_from(d)));
                Ok(sig.is_ok_and(|sig| key.verify(message, &sig).is_ok()))
            }
        };
    }
    curve!(p256, p256);
    curve!(p384, p384);
    curve!(p521, p521);
}

#[cfg(feature = "c2pa-verify")]
fn pss<D>(key: &[u8], message: &[u8], signature: &[u8]) -> Result<bool, &'static str>
where
    D: Digest + sha2::digest::FixedOutputReset + 'static,
{
    use rsa::pkcs1::DecodeRsaPublicKey;
    use rsa::signature::Verifier;
    let key = rsa::PublicKey::from_pkcs1_der(key).map_err(|_| "The certificate's RSA key is unreadable")?;
    let Ok(sig) = rsa::pss::Signature::try_from(signature) else { return Ok(false) };
    Ok(rsa::pss::VerifyingKey::<D>::new(key).verify(message, &sig).is_ok())
}

#[cfg(feature = "c2pa-verify")]
fn ed25519(key: &[u8], message: &[u8], signature: &[u8]) -> Result<bool, &'static str> {
    let key: [u8; 32] = key.try_into().map_err(|_| "The certificate's Ed25519 key is unreadable")?;
    let key = ed25519_dalek::VerifyingKey::from_bytes(&key).map_err(|_| "The certificate's Ed25519 key is unreadable")?;
    let Ok(sig) = ed25519_dalek::Signature::from_slice(signature) else { return Ok(false) };
    Ok(key.verify_strict(message, &sig).is_ok())
}
