//! The IP stack: DHCP, DNS and TCP with `embassy-net`, for any network driver.
//!
//! embassy-net must stay on one executor, and it is on `System`: [`drive`] and [`serve`]. The
//! download runs on a thread of its own, because TLS needs the CPU for too long.
//! So [`TcpStream`] sends each operation to the `System` task and awaits the
//! answer. Only one connection exists at a time; the updater, the only user, needs
//! no more.
//!
//! The socket buffers and embassy-net's own state are in PSRAM: they hold no
//! atomics. The channel and the signal do, so they are statics.
use crate::stream::{Stream, StreamErr};
use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::ffi::CStr;
use core::net::Ipv4Addr;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use embassy_futures::join::join;
use embassy_futures::select::{Either, select};
use embassy_net::dns::DnsQueryType;
use embassy_net::driver::Driver;
use embassy_net::tcp::TcpSocket;
use embassy_net::{Config, ConfigV4, DhcpConfig, Stack, StackResources};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, with_timeout};
use pm_hal::task::{self, TaskHandle};

const TAG: &CStr = c"esp-tls";
/// For each direction of a connection.
const TCP_BUFFER: usize = 5760;
/// After this time a name counts as unknown.
const DNS_LIMIT: Duration = Duration::from_secs(14);
/// Time to deliver the last bytes when a connection is closed.
const CLOSE_LIMIT: Duration = Duration::from_millis(500);
/// The name that the router shows.
const HOSTNAME: &str = "espressif";
/// DHCP, DNS and one TCP connection.
const SOCKETS: usize = 3;

enum Work {
    Connect {
        host: String,
        port: u16,
        timeout_ms: u32,
    },
    /// Fills the buffer up to its length.
    Read {
        buffer: Vec<u8>,
        timeout_ms: u32,
    },
    Write {
        data: Vec<u8>,
        timeout_ms: u32,
    },
    Close,
}
/// The buffer of the request comes back with the number of bytes done.
type Reply = Result<(Vec<u8>, usize), StreamErr>;

/// Each request has a number, and its reply carries the same one. So the reply to a
/// request that nobody waits for any more is recognized and ignored.
static REQUESTS: Channel<CriticalSectionRawMutex, (u32, Work), 2> = Channel::new();
static REPLY: Signal<CriticalSectionRawMutex, (u32, Reply)> = Signal::new();
static NUMBER: AtomicU32 = AtomicU32::new(0);
/// Set while a [`TcpStream`] exists.
static IN_USE: AtomicBool = AtomicBool::new(false);
/// Another connection to an access point begins: the address is void.
static NEW_LINK: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// Set once the task runs.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Forgets the address and asks for a new one as soon as the link is up.
pub fn new_link() {
    NEW_LINK.signal(());
}

/// Hands the stack from one task to the other. It is not thread safe, so both must be on one executor.
struct OnThread {
    stack: Stack<'static>,
    thread: TaskHandle,
}
// SAFETY: `get` gives the stack only to the thread that it came from.
unsafe impl Send for OnThread {}
impl OnThread {
    fn new(stack: Stack<'static>) -> Self {
        OnThread { stack, thread: task::current() }
    }
    fn get(self) -> Stack<'static> {
        assert!(self.thread == task::current(), "both network tasks must run on one executor");
        self.stack
    }
}
static STACK: Signal<CriticalSectionRawMutex, OnThread> = Signal::new();

/// Moves the packets. Never returns.
///
/// This must be a task of its own, apart from [`serve`]: each use of a socket wakes the
/// task that moves the packets. In one task a waiting read would wake itself for ever,
/// and the threads of a lower priority, such as the flash writer, would never run.
pub async fn drive<D: Driver + 'static>(driver: D) {
    let mut seed = [0; 8];
    pm_hal::rng::fill(&mut seed);
    // Above 512 bytes, so this goes to PSRAM. It lives as long as the task: for ever.
    let resources = Box::leak(Box::new(StackResources::<SOCKETS>::new()));
    let (stack, mut runner) =
        embassy_net::new(driver, Config::dhcpv4(dhcp_config()), resources, u64::from_le_bytes(seed));
    STACK.signal(OnThread::new(stack));
    runner.run().await;
}
fn dhcp_config() -> DhcpConfig {
    let mut dhcp = DhcpConfig::default();
    dhcp.hostname = HOSTNAME.try_into().ok();
    // Packets get lost, and the user waits. The default is 10 s and 5 s.
    dhcp.retry_config.discover_timeout = smoltcp::time::Duration::from_secs(2);
    dhcp.retry_config.initial_request_timeout = smoltcp::time::Duration::from_secs(2);
    dhcp
}

/// Serves the [`TcpStream`]s and watches the address. Never returns.
///
/// `got_ip` runs each time DHCP has delivered an address.
pub async fn serve(got_ip: fn(Ipv4Addr)) {
    let stack = STACK.wait().await.get();
    RUNNING.store(true, Ordering::Release);
    let addresses = async {
        let mut has_address = false;
        loop {
            let changed =
                async { if has_address { stack.wait_config_down().await } else { stack.wait_config_up().await } };
            match select(NEW_LINK.wait(), changed).await {
                // The stack may miss a link that is down for a moment only, so the station tells us too.
                Either::First(()) => {
                    stack.set_config_v4(ConfigV4::Dhcp(dhcp_config()));
                    has_address = false;
                }
                Either::Second(()) => {
                    has_address = !has_address;
                    if has_address && let Some(config) = stack.config_v4() {
                        got_ip(config.address.address());
                    }
                }
            }
        }
    };
    join(serve_streams(stack), addresses).await;
}

async fn serve_streams(stack: Stack<'_>) {
    loop {
        // A leftover close of a failed connect is not an error.
        let (number, Work::Connect { host, port, timeout_ms }) = REQUESTS.receive().await else { continue };
        let mut rx = alloc::vec![0; TCP_BUFFER];
        let mut tx = alloc::vec![0; TCP_BUFFER];
        let mut socket = TcpSocket::new(stack, &mut rx, &mut tx);
        if let Err(e) = connect(stack, &mut socket, &host, port, timeout_ms).await {
            REPLY.signal((number, Err(e)));
            continue;
        }
        REPLY.signal((number, Ok((Vec::new(), 0))));
        loop {
            let (number, work) = REQUESTS.receive().await;
            match work {
                Work::Read { mut buffer, timeout_ms } => {
                    let result = limit(stack, timeout_ms, socket.read(&mut buffer)).await;
                    REPLY.signal((number, result.map(|count| (buffer, count))));
                }
                Work::Write { data, timeout_ms } => {
                    let result = limit(stack, timeout_ms, socket.write(&data)).await;
                    REPLY.signal((number, result.map(|count| (data, count))));
                }
                Work::Close | Work::Connect { .. } => break,
            }
        }
        socket.close();
        let _ = with_timeout(CLOSE_LIMIT, socket.flush()).await;
        // Dropping the socket frees it at once. Without this the other side would
        // wait for the rest of the closing handshake.
        socket.abort();
        let _ = with_timeout(CLOSE_LIMIT, socket.flush()).await;
    }
}

async fn connect(
    stack: Stack<'_>,
    socket: &mut TcpSocket<'_>,
    host: &str,
    port: u16,
    timeout_ms: u32,
) -> Result<(), StreamErr> {
    let address = match with_timeout(DNS_LIMIT, stack.dns_query(host, DnsQueryType::A)).await {
        Ok(Ok(found)) if !found.is_empty() && stack.is_config_up() => found[0],
        _ => {
            pm_hal::loge!(TAG, "couldn't get hostname for :{host}:");
            return Err(StreamErr::Failed);
        }
    };
    limit(stack, timeout_ms, socket.connect((address, port))).await
}

/// Loss of the address ends the connection at once. smoltcp would only notice
/// with the next packet that it can send.
async fn limit<T, E>(
    stack: Stack<'_>,
    timeout_ms: u32,
    work: impl Future<Output = Result<T, E>>,
) -> Result<T, StreamErr> {
    let work = select(work, stack.wait_config_down());
    match with_timeout(Duration::from_millis(timeout_ms.into()), work).await {
        Ok(Either::First(Ok(value))) => Ok(value),
        Ok(_) => Err(StreamErr::Failed),
        Err(_) => Err(StreamErr::Timeout),
    }
}

/// A TCP connection, usable on any executor.
pub struct TcpStream {
    /// Travels to the network task and back, so that no memory is shared.
    buffer: Vec<u8>,
}

impl TcpStream {
    /// Looks up the name and connects. The limit applies to the connection attempt.
    pub async fn connect(host: &str, port: u16, timeout_ms: u32) -> Result<TcpStream, StreamErr> {
        if !RUNNING.load(Ordering::Acquire) || IN_USE.swap(true, Ordering::Acquire) {
            return Err(StreamErr::Failed);
        }
        // From here on `drop` ends the connection, also a failed one.
        let stream = TcpStream { buffer: Vec::new() };
        Self::ask(Work::Connect { host: host.to_string(), port, timeout_ms }).await?;
        Ok(stream)
    }

    /// The task answers every request within its time limit.
    async fn ask(work: Work) -> Reply {
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        REQUESTS.send((number, work)).await;
        loop {
            let (answered, reply) = REPLY.wait().await;
            if answered == number {
                return reply;
            }
        }
    }
}

impl Stream for TcpStream {
    async fn read(&mut self, buf: &mut [u8], timeout_ms: u32) -> Result<usize, StreamErr> {
        let mut buffer = core::mem::take(&mut self.buffer);
        buffer.resize(buf.len().min(TCP_BUFFER), 0);
        let (buffer, count) = Self::ask(Work::Read { buffer, timeout_ms }).await?;
        buf[..count].copy_from_slice(&buffer[..count]);
        self.buffer = buffer;
        Ok(count)
    }

    async fn write(&mut self, data: &[u8], timeout_ms: u32) -> Result<usize, StreamErr> {
        let mut buffer = core::mem::take(&mut self.buffer);
        buffer.clear();
        buffer.extend_from_slice(&data[..data.len().min(TCP_BUFFER)]);
        let (buffer, count) = Self::ask(Work::Write { data: buffer, timeout_ms }).await?;
        self.buffer = buffer;
        Ok(count)
    }
}

impl Drop for TcpStream {
    fn drop(&mut self) {
        // There is room: one operation at most is under way, and it was received.
        let _ = REQUESTS.try_send((0, Work::Close));
        IN_USE.store(false, Ordering::Release);
    }
}

#[doc(hidden)]
pub fn reset() {
    REQUESTS.clear();
    REPLY.reset();
    NEW_LINK.reset();
    STACK.reset();
    IN_USE.store(false, Ordering::Release);
    RUNNING.store(false, Ordering::Release);
}
