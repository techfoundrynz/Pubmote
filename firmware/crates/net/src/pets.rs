//! Downloads a pet from the Pubmote server, on the TLS thread of the update.
use crate::{
    http::{Client, Config},
    stream::Connector,
    update::{Network, on_tls_thread},
};
use alloc::{string::String, vec::Vec};
use pm_core::pets::*;
use pm_hal::{EspErr, EspResult, exec, task};

/// Read at once, between two questions whether the pet is still wanted.
const PIECE: usize = 4096;
const CATALOG_MAX: usize = 1024;

pub enum Part {
    /// Comes first.
    Info(Pet),
    /// The pixels of the next row. A row at a time, so that no large block of memory is needed.
    Row(Vec<u8>),
}

/// Gives all parts of the pet on this page of the catalog to `show`, on another thread. Stops early if it is no longer
/// `wanted`.
pub async fn fetch_pet(
    page: u32,
    wanted: impl Fn() -> bool + Send + 'static,
    show: impl Fn(Part) + Send + 'static,
) -> EspResult {
    on_tls_thread(move || exec::block_on(download_pet(&Network, pm_board::API_BASE_URL, page, wanted, show))).await
}
/// [`fetch_pet`] with any connection and server.
#[doc(hidden)]
pub async fn download_pet(
    connector: &impl Connector,
    server: &str,
    page: u32,
    wanted: impl Fn() -> bool,
    show: impl Fn(Part),
) -> EspResult {
    let config = Config { url: &catalog_url(server, page), timeout_ms: 15000, buffer_size: PIECE };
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
    request(client).await?;
    let mut header = [0; PET_HEADER.len()];
    read(client, &mut header).await?;
    if header != PET_HEADER {
        return Err(EspErr::INVALID_RESPONSE);
    }
    for _ in 0..PET_ROWS {
        let mut row = Vec::new();
        row.try_reserve_exact(PET_ROW_BYTES).map_err(|_| EspErr::NO_MEM)?;
        row.resize(PET_ROW_BYTES, 0);
        for piece in row.chunks_mut(PIECE) {
            check()?;
            read(client, piece).await?;
            // Leaves time for the rest of core 0.
            task::delay_ms(1);
        }
        show(Part::Row(row));
    }
    if client.is_complete_data_received() { Ok(()) } else { Err(EspErr::INVALID_SIZE) }
}
async fn request<C: Connector>(client: &mut Client<'_, C>) -> EspResult {
    client.open().await?;
    client.fetch_headers().await?;
    if client.status_code() == 200 { Ok(()) } else { Err(EspErr::INVALID_RESPONSE) }
}
async fn read<C: Connector>(client: &mut Client<'_, C>, data: &mut [u8]) -> EspResult {
    if client.read(data).await? == data.len() { Ok(()) } else { Err(EspErr::INVALID_SIZE) }
}
