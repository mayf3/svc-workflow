//! Exact two-branch protocol double used before and after fixture preparation.
use std::{os::unix::fs::PermissionsExt, path::PathBuf};

pub fn checked() -> PathBuf {
    let bin = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/m5_assistance/t7_fixture.sh");
    let metadata = std::fs::symlink_metadata(&bin).unwrap();
    assert!(metadata.is_file() && metadata.permissions().mode() & 0o100 != 0);
    let bytes = std::fs::read(&bin).unwrap();
    assert_eq!(bytes, include_bytes!("t7_fixture.sh"));
    assert_eq!(
        hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&bytes)),
        "e8764a8efec666fe24867205f0fb9a5638cecd6882f840a62ca83df0ce40d4cb"
    );
    bin
}
