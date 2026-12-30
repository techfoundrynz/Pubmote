//! Downloads a pet from the Pubmote server, on the TLS thread of the update.
use crate::{
    http::{Client, Config},
    stream::Connector,
    update::{Network, on_tls_thread},
};
use alloc::{string::String, sync::Arc, vec::Vec};
use pm_core::{pet_player::Animation, pets::*};
use pm_hal::{EspErr, EspResult, exec, task};

/// Read at once, between two questions whether the pet is still wanted.
const PIECE: usize = 4096;
const CATALOG_MAX: usize = 1024;

pub enum Part {
    /// Comes first.
    Info(Pet),
    /// Percent of the picture.
    Progress(usize),
    /// Only has the first animation.
    Preview(PetPicture),
    /// The last part, with the file.
    Picture(PetPicture, Arc<Vec<u8>>),
}

/// Gives all parts of the pet on this page of the catalog to `show`, on another thread. Stops early if it is no longer
/// `wanted`. `NOT_FOUND` if no pet fits to `search`.
pub async fn fetch_pet(
    search: String,
    page: u32,
    wanted: impl Fn() -> bool + Send + 'static,
    show: impl Fn(Part) + Send + 'static,
) -> EspResult {
    let url = catalog_url(pm_board::API_BASE_URL, &search, page);
    on_tls_thread(move || exec::block_on(download_pet(&Network, pm_board::API_BASE_URL, &url, wanted, show))).await
}
/// [`fetch_pet`] with any connection and server.
#[doc(hidden)]
pub async fn download_pet(
    connector: &impl Connector,
    server: &str,
    catalog: &str,
    wanted: impl Fn() -> bool,
    show: impl Fn(Part),
) -> EspResult {
    let config = Config { url: catalog, timeout_ms: 15000, buffer_size: PIECE };
    let mut client = Client::new(connector, &config).ok_or(EspErr::INVALID_ARG)?;
    let result = download(&mut client, server, wanted, show).await;
    client.close().await;
    result
}
async fn download<C: Connector>(
    client: &mut Client<'_, C>,
    server: &str,
    wanted: impl Fn() -> bool,
    show: impl Fn(Part),
) -> EspResult {
    let check = || if wanted() { Ok(()) } else { Err(EspErr::INVALID_STATE) };
    check()?;
    request(client).await?;
    let mut text = alloc::vec![0; CATALOG_MAX];
    let count = client.read(&mut text).await?;
    let pet = parse_catalog(&String::from_utf8_lossy(&text[..count])).filter(|_| client.is_complete_data_received());
    let pet = pet.ok_or(EspErr::INVALID_RESPONSE)?;
    check()?;
    client.set_url(&pet_url(server, &pet.id)).await?;
    show(Part::Info(pet));
    let size = request(client).await? as usize;
    if !(1..=PET_FILE_MAX).contains(&size) {
        return Err(EspErr::INVALID_SIZE);
    }
    let mut decoder = PetDecoder::new().ok_or(EspErr::NO_MEM)?;
    let mut file = Vec::new();
    file.try_reserve_exact(size).map_err(|_| EspErr::NO_MEM)?;
    file.resize(size, 0);
    let mut percent = None;
    let mut preview = false;
    for start in (0..size).step_by(PIECE) {
        check()?;
        // Each one draws the page again.
        let now = start * 20 / size * 5;
        if percent.replace(now) != Some(now) {
            show(Part::Progress(now));
        }
        let end = size.min(start + PIECE);
        if client.read(&mut file[start..end]).await? != end - start {
            return Err(EspErr::INVALID_SIZE);
        }
        decoder.read(&file[..end]).ok_or(EspErr::INVALID_RESPONSE)?;
        if !preview && decoder.has(Animation::Idle) {
            preview = true;
            show(Part::Preview(decoder.preview().ok_or(EspErr::NO_MEM)?));
        }
        // Leaves time for the rest of core 0.
        task::delay_ms(1);
    }
    let picture = decoder.finish().ok_or(EspErr::INVALID_RESPONSE)?;
    show(Part::Picture(picture, Arc::new(file)));
    Ok(())
}
/// Returns the length of the answer.
async fn request<C: Connector>(client: &mut Client<'_, C>) -> EspResult<u64> {
    client.open().await?;
    let length = client.fetch_headers().await?;
    match client.status_code() {
        200 => Ok(length),
        404 => Err(EspErr::NOT_FOUND),
        _ => Err(EspErr::INVALID_RESPONSE),
    }
}
