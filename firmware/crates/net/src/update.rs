//! The update client: asks for the releases, and downloads and
//! installs one.
//!
//! TLS needs the CPU for too long at a time and too much stack for an executor. So
//! both jobs run on a thread with a stack in PSRAM. It must not touch the flash,
//! whose driver turns PSRAM off: every flash access goes through `exec::on_worker`.
//! It is on core 0, because the allocator gives small blocks of that core internal
//! RAM, and rustls needs that for its reference counts.
use crate::{
    http::{Client, Config},
    ip::TcpStream,
    stream::Connector,
    tls::TlsStream,
};
use alloc::{string::String, vec::Vec};
use core::{
    ffi::CStr,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
};
pub use pm_core::update::{Asset, AssetUrls, FirmwareVersion, Offer, OtaGate, newer_releases};
use pm_core::update::{MANIFEST_CAPACITY, ManifestError, Progress, manifest_url, parse_manifest, valid_asset_url};
use pm_hal::{EspErr, EspResult, exec, flash, loge, logi, task};
use pm_storage::ota::OtaWriter;

const TAG: &CStr = c"PUBMOTE-OTA";
const CHUNK: usize = 4096;
const MAX_REDIRECTS: u32 = 10;
/// The handshake with its big-number arithmetic is the deepest part. A real update from GitHub, where one certificate
/// needs P-384, used 41 KB. The stack is in PSRAM, so a large one costs little.
const STACK_BYTES: u32 = 64 * 1024;

/// Lets the user cancel an update until the image is about to be selected. The
/// implementation is a static, since a thread and the screen share it.
pub trait OtaControl: Sync {
    fn cancelled(&self) -> bool;
    /// Claims the last step against a cancellation, atomically. After `true` the
    /// caller must not cancel before `apply_ota` returns.
    fn begin_commit(&self) -> bool;
}

/// The internet, through the Wi-Fi station.
pub(crate) struct Network;
impl Connector for Network {
    type Stream = TlsStream<TcpStream>;
    async fn connect_tls(&self, host: &str, port: u16, timeout_ms: u32) -> EspResult<Self::Stream> {
        let tcp = TcpStream::connect(host, port, timeout_ms).await.map_err(|_| EspErr::HTTP_CONNECT)?;
        TlsStream::connect(tcp, host, timeout_ms).await.map_err(|_| EspErr::HTTP_CONNECT)
    }
}

static STACK: task::PsramStack = task::PsramStack::new();
static BUSY: AtomicBool = AtomicBool::new(false);
/// One job at a time. When the caller is dropped, the job still runs to its end.
pub(crate) async fn on_tls_thread<R: Send + 'static>(
    job: impl FnOnce() -> EspResult<R> + Send + 'static,
) -> EspResult<R> {
    if BUSY.swap(true, SeqCst) {
        return Err(EspErr::INVALID_STATE);
    }
    let job = move || {
        let result = job();
        logi!(TAG, "Updater stack minimum free: {} bytes", task::current().stack_high_water());
        BUSY.store(false, SeqCst);
        result
    };
    exec::run_blocking_on(&STACK, c"update", STACK_BYTES, job).await.unwrap_or_else(|error| {
        // It never started.
        BUSY.store(false, SeqCst);
        Err(error)
    })
}

/// The newest releases for this board. `NOT_FOUND` if there are none.
pub async fn fetch_all_asset_urls(board: &str) -> EspResult<AssetUrls> {
    let url = manifest_url(pm_board::API_BASE_URL, board).ok_or(EspErr::INVALID_ARG)?;
    on_tls_thread(move || exec::block_on(fetch_manifest(&Network, &url))).await
}
/// Downloads the image, checks it, and selects it for the next start. Any error or
/// a cancellation leaves the boot selection as it was. `progress` gets texts for
/// the screen, on another thread.
pub async fn apply_ota(url: &str, progress: fn(&str), control: &'static dyn OtaControl) -> EspResult {
    let url = String::from(url);
    on_tls_thread(move || exec::block_on(install(&Network, &url, progress, control))).await
}

/// `fetch_all_asset_urls` with any connection.
#[doc(hidden)]
pub async fn fetch_manifest(connector: &impl Connector, url: &str) -> EspResult<AssetUrls> {
    let config = Config { url, timeout_ms: 15000, buffer_size: 1024 };
    let mut client = Client::new(connector, &config).ok_or(EspErr::NO_MEM)?;
    client.set_header("Accept", "application/json");
    let mut body = Vec::new();
    let mut overflow = false;
    let result = client
        .perform(|data| {
            overflow |= data.len() >= MANIFEST_CAPACITY - body.len();
            if !overflow {
                body.extend_from_slice(data);
            }
        })
        .await;
    if overflow {
        return Err(EspErr::INVALID_RESPONSE);
    }
    result?;
    if client.status_code() != 200 {
        return Err(EspErr::INVALID_RESPONSE);
    }
    drop(client);
    parse_manifest(&String::from_utf8_lossy(&body)).map_err(|error| match error {
        ManifestError::Invalid => EspErr::INVALID_RESPONSE,
        ManifestError::NoRelease => EspErr::NOT_FOUND,
    })
}

/// `apply_ota` with any connection.
#[doc(hidden)]
pub async fn install(connector: &impl Connector, url: &str, progress: fn(&str), control: &dyn OtaControl) -> EspResult {
    if !valid_asset_url(url) {
        return Err(EspErr::INVALID_ARG);
    }
    check(control)?;
    let config = Config { url, timeout_ms: 5000, buffer_size: CHUNK };
    let mut client = Client::new(connector, &config).ok_or(EspErr::NO_MEM)?;
    progress("Connecting to server...");
    let downloaded = download(&mut client, progress, control).await;
    // Frees the memory of TLS before the image is checked.
    client.close().await;
    drop(client);
    let result = match downloaded {
        Ok(writer) if !control.cancelled() && control.begin_commit() => {
            progress("Download complete\nValidating...");
            writer.finish().await
        }
        Ok(_) => Err(EspErr::INVALID_STATE),
        Err(error) => Err(error),
    };
    result.inspect_err(|error| loge!(TAG, "OTA stopped: {error}"))
}
fn check(control: &dyn OtaControl) -> EspResult {
    if control.cancelled() { Err(EspErr::INVALID_STATE) } else { Ok(()) }
}

/// Any error drops the writer, and the boot selection stays as it was.
async fn download<C: Connector>(
    client: &mut Client<'_, C>,
    progress: fn(&str),
    control: &dyn OtaControl,
) -> EspResult<OtaWriter> {
    let size = open(client, control).await?;
    check(control)?;
    let mut writer = exec::on_worker(move || {
        let partition = flash::next_update_partition().ok_or(EspErr::INVALID_SIZE)?;
        if size > partition.size.into() {
            return Err(EspErr::INVALID_SIZE);
        }
        Ok((OtaWriter::new(partition)?, u64::from(partition.size)))
    })
    .await?;
    let mut buffer = alloc::vec![0; CHUNK];
    let mut shown = Progress::default();
    let mut done = 0;
    loop {
        check(control)?;
        let count = client.read(&mut buffer).await;
        check(control)?;
        let count = match count {
            Ok(0) if client.is_complete_data_received() => break,
            Err(EspErr::HTTP_EAGAIN) => return Err(EspErr::TIMEOUT),
            // A download that stalls or is cut short fails. It is not tried again.
            Ok(0) | Err(_) => return Err(EspErr::FAIL),
            Ok(count) => count,
        };
        if count as u64 > writer.1 - done {
            return Err(EspErr::INVALID_SIZE);
        }
        // The writer and the data travel to `Worker` and back.
        let written;
        (writer, buffer, written) = exec::on_worker(move || {
            let written = writer.0.write(&buffer[..count]);
            (writer, buffer, written)
        })
        .await;
        written?;
        done += count as u64;
        if let Some(text) = shown.text(done, size) {
            progress(&text);
        }
        // Leaves time for the rest of core 0.
        task::delay_ms(10);
    }
    if done == 0 || (size > 0 && done != size) {
        return Err(EspErr::INVALID_RESPONSE);
    }
    Ok(writer.0)
}
/// Follows the redirects, each with full certificate checks. Returns the size of
/// the image, 0 if unknown.
async fn open<C: Connector>(client: &mut Client<'_, C>, control: &dyn OtaControl) -> EspResult<u64> {
    for redirects in 0..=MAX_REDIRECTS {
        check(control)?;
        client.open().await?;
        check(control)?;
        let size = client.fetch_headers().await;
        check(control)?;
        let size = size.map_err(|_| EspErr::FAIL)?;
        match client.status_code() {
            200 => return Ok(size),
            301 | 302 | 303 | 307 | 308 if redirects < MAX_REDIRECTS => {}
            _ => break,
        }
        // Refuses to leave https.
        client.set_redirection().await?;
        client.close().await;
    }
    Err(EspErr::INVALID_RESPONSE)
}

pub fn parse_version_string(text: &str) -> FirmwareVersion {
    let version = FirmwareVersion::parse(text);
    let FirmwareVersion { major, minor, patch } = version;
    let text = pm_core::update::without_v(text);
    logi!(TAG, "Parsed version string '{text}' into {major}.{minor}.{patch}");
    version
}
