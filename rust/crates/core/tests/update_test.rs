//! Release list, asset addresses and version numbers.
use pm_core::update::*;

const URL: &str = "https://github.com/techfoundrynz/Pubmote/releases/download/v1.0.0/test.bin";

fn manifest(stable: &str) -> String {
    format!(r#"{{"stable":{stable},"prerelease":null,"nightly":null}}"#)
}

#[test]
fn only_release_files_of_our_repository() {
    assert!(valid_asset_url(URL));
    assert!(valid_asset_url(&URL.replace("Pubmote", "pubmote")));
    let bad = [
        "",
        ".bin",
        "http://github.com/techfoundrynz/Pubmote/releases/download/v1.0.0/test.bin",
        "https://github.com.evil.example/techfoundrynz/Pubmote/releases/download/v1/test.bin",
        "https://github.com/techfoundrynz/PubMote/releases/download/v1.0.0/test.bin",
        "https://github.com/techfoundrynz/Other/releases/download/v1.0.0/test.bin",
        "https://github.com/someone/Pubmote/releases/download/v1.0.0/test.bin",
        "https://github.com/techfoundrynz/Pubmote/archive/test.bin",
        "https://github.com/techfoundrynz/Pubmote/releases/download/v1.0.0/test.elf",
        "https://github.com/techfoundrynz/Pubmote/releases/download/v1.0.0/test.bin ",
        "https://github.com/techfoundrynz/Pubmote/releases/download/a?b.bin",
        "https://github.com/techfoundrynz/Pubmote/releases/download/a#b.bin",
        "https://github.com/techfoundrynz/Pubmote/releases/download/a\\b.bin",
        "https://github.com/techfoundrynz/Pubmote/releases/download/a b.bin",
        "https://github.com/techfoundrynz/Pubmote/releases/download/a\r\nb.bin",
        "https://github.com/techfoundrynz/Pubmote/releases/download/\u{e4}.bin",
    ];
    for url in bad {
        assert!(!valid_asset_url(url), "{url:?}");
    }
    let long = |length: usize| URL.replace("test", &"x".repeat(length - URL.len() + 4));
    assert_eq!(long(511).len(), 511);
    assert!(valid_asset_url(&long(511)) && !valid_asset_url(&long(512)));
}
#[test]
fn board_names() {
    let url = manifest_url("https://api.example", "pingumote_s3").unwrap();
    assert_eq!(url, "https://api.example/ota/v1/releases?board=pingumote_s3");
    assert!(manifest_url("", &"a".repeat(96)).is_some());
    for bad in ["", "Board", "a-b", "a b", "a&b", &"a".repeat(97)] {
        assert_eq!(manifest_url("", bad), None, "{bad}");
    }
}
#[test]
fn channels() {
    let asset = |tag: &str| Some(Asset { url: URL.into(), tag: tag.into() });
    let entry = |tag: &str| format!(r#"{{"url":"{URL}","tag":"{tag}","size":5}}"#);
    let all = format!(r#"{{"stable":{},"prerelease":{},"nightly":{}}}"#, entry("v1"), entry("v2"), entry("n"));
    let expected = AssetUrls { stable: asset("v1"), prerelease: asset("v2"), nightly: asset("n") };
    assert_eq!(parse_manifest(&all), Ok(expected));
    assert_eq!(parse_manifest(&manifest(&entry("v1"))).unwrap().prerelease, None);
    assert_eq!(parse_manifest(&manifest("null")), Err(ManifestError::NoRelease));
    assert!(parse_manifest(&manifest(&entry(&"t".repeat(31)))).is_ok());
}
#[test]
fn bad_lists() {
    let mut bad = vec![
        "".to_string(),
        "null".into(),
        "[]".into(),
        "{}".into(),
        r#"{"stable":null,"prerelease":null}"#.into(),
        r#"{"Stable":null,"prerelease":null,"nightly":null}"#.into(),
        manifest("null") + "x",
        manifest("5"),
        manifest("{}"),
        manifest(&format!(r#"{{"url":"{URL}"}}"#)),
        manifest(&format!(r#"{{"url":"{URL}","tag":""}}"#)),
        manifest(&format!(r#"{{"url":"{URL}","tag":5}}"#)),
        manifest(&format!(r#"{{"url":"{URL}","tag":"{}"}}"#, "t".repeat(32))),
        manifest(r#"{"url":"https://evil.example/a.bin","tag":"v1"}"#),
        // Would need too much stack.
        "[".repeat(2000),
        manifest(&format!("{}{}", "[".repeat(16), "]".repeat(16))),
    ];
    bad.push(manifest(&"[\"\\\"[\",".repeat(200)));
    for text in bad {
        assert_eq!(parse_manifest(&text), Err(ManifestError::Invalid), "{text}");
    }
    // Brackets inside a text do not count.
    let extra = format!(r#"{{"stable":null,"prerelease":null,"nightly":null,"note":"{}\""}}"#, "[".repeat(100));
    assert_eq!(parse_manifest(&extra), Err(ManifestError::NoRelease));
}
#[test]
fn versions_like_sscanf() {
    let cases = [
        ("v1.2.3", (1, 2, 3)),
        ("V1.2.3", (1, 2, 3)),
        ("1.2.3-beta.4", (1, 2, 3)),
        ("vv1.2.3", (0, 0, 0)),
        ("1.2", (1, 2, 0)),
        ("1..3", (1, 0, 0)),
        ("1. 2.\t3", (1, 2, 3)),
        ("1 .2.3", (1, 0, 0)),
        ("-1.+2.3", (-1, 2, 3)),
        ("nightly", (0, 0, 0)),
        ("", (0, 0, 0)),
        ("99999999999999999999.1.1", (i32::MAX, 1, 1)),
    ];
    for (text, (major, minor, patch)) in cases {
        assert_eq!(FirmwareVersion::parse(text), FirmwareVersion { major, minor, patch }, "{text}");
    }
    let order = ["0.9.9", "0.10.0", "0.10.1", "1.0.0", "1.0.10", "1.2.0", "10.0.0"].map(FirmwareVersion::parse);
    assert!(order.is_sorted_by(|a, b| a < b));
}
#[test]
fn progress_only_when_the_percentage_changes() {
    let mut progress = Progress::default();
    assert_eq!(progress.text(4096, 1 << 20).as_deref(), Some("Downloading...\n0%\n4/1024 KB"));
    assert_eq!(progress.text(8192, 1 << 20), None);
    assert_eq!(progress.text(1 << 20, 1 << 20).as_deref(), Some("Downloading...\n100%\n1024/1024 KB"));
    // Without a known size.
    let mut progress = Progress::default();
    assert_eq!(progress.text(4096, 0).as_deref(), Some("Downloading...\n0%\n4/0 KB"));
    assert_eq!(progress.text(8192, 0), None);
}
#[test]
fn offers_only_newer_releases() {
    let asset = |tag: &str| Some(Asset { url: format!("https://x/{tag}"), tag: tag.into() });
    let names = |stable: &str, prerelease: Option<Asset>| -> Vec<String> {
        let assets = AssetUrls { stable: asset(stable), prerelease, nightly: asset("v9.9.9") };
        let installed = FirmwareVersion { major: 0, minor: 11, patch: 2 };
        newer_releases(&assets, installed, FirmwareVersion::parse).into_iter().map(|o| o.name).collect()
    };
    assert_eq!(names("v0.11.3", asset("v0.12.0")), ["v0.11.3", "v0.12.0 (Prerelease)"]);
    assert_eq!(names("v0.11.2", asset("v0.12.0")), ["v0.12.0 (Prerelease)"]);
    assert_eq!(names("v1.0.0", None), ["v1.0.0"]);
    assert_eq!(names("v0.10.9", asset("v0.11.1")), [""; 0]);
}
/// tests/radio/ota_gate_test.cpp
#[test]
fn leaving_and_the_last_step_exclude_each_other() {
    let gate = OtaGate::new();
    assert!(gate.request_cancel() && !gate.is_cancelled());
    gate.start();
    assert!(gate.request_cancel() && gate.is_cancelled());
    assert!(!gate.begin_commit());
    gate.start();
    assert!(gate.begin_commit());
    assert!(!gate.request_cancel() && !gate.is_cancelled());
    assert!(!gate.begin_commit());
    gate.finish();
    assert!(gate.request_cancel());
}
