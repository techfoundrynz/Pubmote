//! The whole client against the real servers. Only downloads, nothing is sent but the request that every remote
//! makes. Not part of a normal run: `cargo test -p pm-net --test real_network -- --ignored --nocapture`.
mod common;
use common::*;
use pm_net::http::{Client, Config};

/// Follows redirects as the updater does. Returns the status and the body.
async fn fetch(url: &str, limit: usize) -> (i32, Vec<u8>, bool) {
    let mut client =
        Client::new(&RealNetwork, &Config { url, timeout_ms: 15000, buffer_size: 4096 }).expect("a good URL");
    for _ in 0..=10 {
        let started = std::time::Instant::now();
        client.open().await.unwrap();
        let length = client.fetch_headers().await.unwrap();
        println!("{} {} bytes, {:?}", client.status_code(), length, started.elapsed());
        if client.status_code() / 100 != 3 {
            break;
        }
        client.set_redirection().await.unwrap();
        client.close().await;
    }
    let mut all = Vec::new();
    let mut buf = vec![0; 4096];
    while all.len() < limit {
        match client.read(&mut buf).await.unwrap() {
            0 => break,
            count => all.extend(&buf[..count]),
        }
    }
    let complete = client.is_complete_data_received();
    client.close().await;
    (client.status_code(), all, complete)
}

#[test]
#[ignore = "needs the internet"]
fn release_list_and_asset() {
    let _g = pm_hal::fake::start();
    let list = "https://api.pubmote.com/ota/v1/releases?board=pingumote_esp32s3_touch_amoled_132";
    let (status, body, complete) = block_on(fetch(list, usize::MAX));
    let body = String::from_utf8(body).unwrap();
    println!("{body}");
    assert!(status == 200 && complete);
    let at = body.find("https://github.com/").unwrap();
    let url = body[at..].split('"').next().unwrap();
    let (status, image, complete) = block_on(fetch(url, usize::MAX));
    println!("{} bytes from {url}", image.len());
    assert!(status == 200 && complete && image[0] == 0xE9);
    if let Ok(path) = std::env::var("PUBMOTE_SAVE_IMAGE") {
        std::fs::write(path, &image).unwrap();
    }
}

/// The released image of the C++ firmware, from GitHub into the fake flash.
#[test]
#[ignore = "needs the internet"]
fn installs_the_newest_release() {
    use pm_net::update::{OtaControl, fetch_manifest, install};
    struct Always;
    impl OtaControl for Always {
        fn cancelled(&self) -> bool {
            false
        }
        fn begin_commit(&self) -> bool {
            true
        }
    }
    let _g = pm_hal::fake::start();
    let list = "https://api.pubmote.com/ota/v1/releases?board=pingumote_esp32s3_touch_amoled_132";
    let stable = pm_hal::fake::exec::block_on(fetch_manifest(&RealNetwork, list)).unwrap().stable.unwrap();
    let show = |text: &str| println!("{}", text.replace('\n', " "));
    let result = pm_hal::fake::exec::block_on(install(&RealNetwork, &stable.url, show, &Always));
    assert_eq!(result, Ok(()));
    assert_eq!(pm_hal::flash::boot_partition().unwrap().address, 0x70_0000);
}
