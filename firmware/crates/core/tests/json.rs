//! `json` against vectors written by the real cJSON 1.7.19
//! (`firmware/tests/tools/gen_json_golden.c`).
use pm_core::json::Json;

fn unhex(text: &str) -> String {
    let bytes = (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect();
    String::from_utf8(bytes).unwrap()
}

#[test]
fn matches_cjson() {
    // PUBMOTE_JSON_GOLDEN can name a larger generated file for a fuzz run.
    let path = std::env::var("PUBMOTE_JSON_GOLDEN")
        .unwrap_or(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/golden/console/json.txt").into());
    // The deepest documents need more than the default test stack in debug builds.
    let run = move || {
        let mut checked = 0;
        for line in std::fs::read_to_string(path).unwrap().lines() {
            let fields: Vec<&str> = line.split(' ').collect();
            match fields[..] {
                ["p", input, expected] => {
                    let input = unhex(input);
                    let printed = Json::parse(&input).map(|value| value.to_text());
                    let expected = (expected != "-").then(|| unhex(expected));
                    assert_eq!(printed, expected, "input {input:?}");
                }
                ["n", bits, expected] => {
                    let value = f64::from_bits(u64::from_str_radix(bits, 16).unwrap());
                    assert_eq!(Json::Number(value).to_text(), expected, "{value:e}");
                }
                _ => panic!("bad line {line:?}"),
            }
            checked += 1;
        }
        assert!(checked > 3000);
    };
    std::thread::Builder::new().stack_size(64 << 20).spawn(run).unwrap().join().unwrap();
}

#[test]
fn builds_and_reads_objects() {
    let mut reply = Json::object();
    reply.add("kind", "x\"\u{1}é").add("ok", true).add("list", vec![Json::Null, 4294967295u32.into()]).add("ok", false);
    assert_eq!(reply.to_text(), "{\"kind\":\"x\\\"\\u0001é\",\"ok\":true,\"list\":[null,4294967295],\"ok\":false}");
    assert_eq!(reply.get("ok"), Some(&Json::Bool(true)));
    assert_eq!(reply.get("OK"), None);
    // Found by a fuzz run: the bad \u takes half of the escaped backslash.
    assert_eq!(Json::parse("\"\\u\u{feff}\\\\\"").unwrap().to_text(), "\"\"");
    assert_eq!(reply.get("kind").and_then(Json::as_str), Some("x\"\u{1}é"));
}
