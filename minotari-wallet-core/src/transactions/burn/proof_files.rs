//! Where complete burn claim proof files live on disk.

use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
};

use anyhow::anyhow;
use tokio::fs;

const CLAIM_PUBLIC_KEY_HEX_LEN: usize = 64;
const COMMITMENT_BYTES_LEN: usize = 32;

fn is_canonical_hex_32(s: &str) -> bool {
    s.len() == CLAIM_PUBLIC_KEY_HEX_LEN && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Validates `claim_public_key_hex` (64 ASCII hex chars) and `commitment` (32 bytes),
/// returning `<burn_proofs_dir>/<claim_public_key_lower>-<commitment_hex>.json`.
///
/// Rejecting non-hex characters and path separators before joining guarantees that
/// proof file lookups, writes, and removals never escape `burn_proofs_dir`.
pub fn checked_proof_file_path(
    burn_proofs_dir: &Path,
    claim_public_key_hex: &str,
    commitment: &[u8],
) -> Result<PathBuf, anyhow::Error> {
    if !is_canonical_hex_32(claim_public_key_hex) {
        return Err(anyhow!(
            "Invalid burn proof claim_public_key: expected 64 ASCII hex characters"
        ));
    }
    if commitment.len() != COMMITMENT_BYTES_LEN {
        return Err(anyhow!(
            "Invalid burn proof commitment length: expected 32 bytes, got {}",
            commitment.len()
        ));
    }
    Ok(burn_proofs_dir.join(format!(
        "{}-{}.json",
        claim_public_key_hex.to_ascii_lowercase(),
        hex::encode(commitment)
    )))
}

pub fn proof_file_path(burn_proofs_dir: &Path, claim_public_key_hex: &str, commitment: &[u8]) -> PathBuf {
    let sanitized_claim_key: String = claim_public_key_hex
        .chars()
        .map(|c| {
            if c.is_ascii_hexdigit() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    burn_proofs_dir.join(format!("{}-{}.json", sanitized_claim_key, hex::encode(commitment)))
}

/// Removes a proof file; a file that is already gone is not an error.
pub async fn remove_proof_file(
    burn_proofs_dir: &Path,
    claim_public_key_hex: &str,
    commitment: &[u8],
) -> Result<(), anyhow::Error> {
    let path = checked_proof_file_path(burn_proofs_dir, claim_public_key_hex, commitment)?;
    match fs::remove_file(path).await {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// Synchronous counterpart of [`remove_proof_file`] for blocking rollback paths.
pub fn remove_proof_file_sync(
    burn_proofs_dir: &Path,
    claim_public_key_hex: &str,
    commitment: &[u8],
) -> Result<(), anyhow::Error> {
    let path = checked_proof_file_path(burn_proofs_dir, claim_public_key_hex, commitment)?;
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn remove_proof_file_refuses_traversal_and_preserves_files_outside_burn_proofs_dir() {
        let outer = tempfile::tempdir().expect("temp dir");
        let burn_proofs_dir = outer.path().join("burn_proofs");
        std::fs::create_dir_all(&burn_proofs_dir).expect("create burn_proofs dir");

        let commitment = [7u8; 32];
        let commitment_hex = hex::encode(commitment);
        let outside_victim = outer.path().join(format!("victim-{commitment_hex}.json"));
        std::fs::write(&outside_victim, "sensitive outside json").expect("write outside victim");

        let res = remove_proof_file(&burn_proofs_dir, "../victim", &commitment).await;
        assert!(res.is_err(), "path traversal claim_public_key must be rejected");
        assert!(
            outside_victim.exists(),
            "remove_proof_file must never delete files outside burn_proofs_dir"
        );

        let abs_prefix = outer.path().join("abs_victim");
        let abs_victim = outer.path().join(format!("abs_victim-{commitment_hex}.json"));
        std::fs::write(&abs_victim, "sensitive absolute json").expect("write abs victim");
        let abs_res = remove_proof_file(&burn_proofs_dir, abs_prefix.to_str().expect("utf8 path"), &commitment).await;
        assert!(abs_res.is_err(), "absolute claim_public_key path must be rejected");
        assert!(
            abs_victim.exists(),
            "remove_proof_file must never delete absolute paths outside burn_proofs_dir"
        );
    }

    #[test]
    fn proof_file_path_normalizes_uppercase_claim_public_key_hex() {
        let dir = Path::new("/tmp/burn_proofs_case_check");
        let upper = "AB".repeat(32);
        let lower = "ab".repeat(32);
        let commitment = [9u8; 32];

        assert_eq!(
            proof_file_path(dir, &upper, &commitment),
            proof_file_path(dir, &lower, &commitment),
            "uppercase claim_public_key hex must resolve to canonical lowercase file name"
        );
    }
}
