use super::installer::{Target, extract_allowlisted, target_for, verify_digest};

#[test]
fn target_map_is_pinned_and_rejects_unknown_platforms() {
    assert_eq!(
        target_for("macos", "aarch64").unwrap().asset,
        "donsetch-darwin-arm64.tar.gz"
    );
    assert_eq!(
        target_for("macos", "x86_64").unwrap().digest,
        "16ed5b479fd43164af2e1464c3caab5f61dc4aa7349499662950687ef7188a93"
    );
    assert_eq!(
        target_for("linux", "aarch64").unwrap().asset,
        "donsetch-linux-arm64.tar.gz"
    );
    assert_eq!(
        target_for("linux", "x86_64").unwrap().digest,
        "400d56b2cb252587634c782923cfd3c4910024fdbf85189c42f97611e98be395"
    );
    assert_eq!(
        target_for("windows", "x86_64").unwrap().executable,
        "donsetch.exe"
    );
    assert!(target_for("windows", "aarch64").is_err());
}

#[test]
fn digest_validation_uses_exact_archive_bytes() {
    assert!(verify_digest(
        b"abc",
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    ));
    assert!(!verify_digest(
        b"abd",
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    ));
}

#[test]
fn archive_extraction_accepts_only_expected_safe_regular_files() {
    let target = Target {
        asset: "fixture",
        digest: "",
        executable: "donsetch",
    };
    let safe = gzip_tar(&[("donsetch", b"binary", b'0')]);
    let files = extract_allowlisted(&safe, target).unwrap();
    assert_eq!(files[0].0, "donsetch");
    assert_eq!(files[0].1, b"binary");

    for bad_name in [
        "../donsetch",
        "subdir/donsetch",
        "/tmp/donsetch",
        "other.txt",
    ] {
        let archive = gzip_tar(&[(bad_name, b"bad", b'0')]);
        assert!(
            extract_allowlisted(&archive, target).is_err(),
            "accepted {bad_name}"
        );
    }
    let link = gzip_tar(&[("donsetch", b"target", b'2')]);
    assert!(extract_allowlisted(&link, target).is_err());
}

fn gzip_tar(entries: &[(&str, &[u8], u8)]) -> Vec<u8> {
    use std::io::Write;
    let mut raw = Vec::new();
    for (name, data, kind) in entries {
        let mut header = [0_u8; 512];
        header[..name.len()].copy_from_slice(name.as_bytes());
        header[100..108].copy_from_slice(b"0000755\0");
        header[108..116].copy_from_slice(b"0000000\0");
        header[116..124].copy_from_slice(b"0000000\0");
        let size = format!("{:011o}\0", data.len());
        header[124..136].copy_from_slice(size.as_bytes());
        header[136..148].copy_from_slice(b"00000000000\0");
        header[148..156].fill(b' ');
        header[156] = *kind;
        let checksum: u32 = header.iter().map(|byte| u32::from(*byte)).sum();
        let checksum = format!("{:06o}\0 ", checksum);
        header[148..156].copy_from_slice(checksum.as_bytes());
        raw.extend_from_slice(&header);
        raw.extend_from_slice(data);
        raw.resize(raw.len().div_ceil(512) * 512, 0);
    }
    raw.resize(raw.len() + 1024, 0);
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(&raw).unwrap();
    encoder.finish().unwrap()
}
