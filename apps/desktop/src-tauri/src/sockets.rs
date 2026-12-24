//! Соединения телефонов: один телефон не должен занять места всего класса.
//! Молчащее соединение закрывается, а при наплыве отказ получает тот, кто занял больше всех.

use axum::serve::{Listener, ListenerExt, TapIo};
use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{Instant, Sleep};

/// Открытых файлов и соединений на программу. На macOS по умолчанию 256 — это около 40 открытых страниц.
const FILES: u64 = 4096;
/// До стольких соединений отказов нет: класс за одним роутером может прийти с одного адреса.
const CROWD: usize = FILES as usize / 4;
/// Наплыв с нескольких адресов: когда соединений втрое больше `CROWD`, каждому адресу — не больше стольких.
/// Одной странице нужно до 7.
const FEW: usize = 32;
/// WebSocket молчать не может: программа опрашивает его каждые 3 секунды.
const IDLE: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Counts {
    all: usize,
    by_ip: HashMap<IpAddr, usize>,
}

#[derive(Clone)]
struct Seats {
    counts: Arc<Mutex<Counts>>,
    crowd: usize,
}

impl Seats {
    fn counts(&self) -> MutexGuard<'_, Counts> {
        self.counts.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn take(&self, ip: IpAddr) -> Option<Seat> {
        let mut counts = self.counts();
        let own = counts.by_ip.get(&ip).copied().unwrap_or(0);
        if (counts.all >= self.crowd && own * 4 >= counts.all) || (counts.all >= self.crowd * 3 && own >= FEW) {
            return None;
        }
        counts.all += 1;
        counts.by_ip.insert(ip, own + 1);
        Some(Seat { seats: self.clone(), ip })
    }
}

struct Seat {
    seats: Seats,
    ip: IpAddr,
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut counts = self.seats.counts();
        counts.all -= 1;
        if let Some(own) = counts.by_ip.get_mut(&self.ip) {
            *own -= 1;
            if *own == 0 {
                counts.by_ip.remove(&self.ip);
            }
        }
    }
}

pub struct Phones {
    listener: TcpListener,
    seats: Seats,
    idle: Duration,
}

pub type PhoneListener = TapIo<Phones, fn(&mut PhoneSocket)>;

/// `tap_io` ничего не делает: с ним axum умеет назвать обработчику адрес телефона.
fn listener(listener: TcpListener, crowd: usize, idle: Duration) -> PhoneListener {
    let seats = Seats { counts: Arc::default(), crowd };
    Phones { listener, seats, idle }.tap_io(|_| {})
}

pub fn phones(tcp: TcpListener) -> PhoneListener {
    let files = raise_file_limit();
    listener(tcp, CROWD.min(files / 4), IDLE)
}

/// Возвращает, сколько файлов и соединений теперь можно открыть.
#[cfg(unix)]
fn raise_file_limit() -> usize {
    let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: обе функции получают указатель на живую структуру нужного типа.
    unsafe {
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) != 0 {
            return 256;
        }
        let wanted = libc::rlimit { rlim_cur: FILES.min(limit.rlim_max), rlim_max: limit.rlim_max };
        if limit.rlim_cur < wanted.rlim_cur && libc::setrlimit(libc::RLIMIT_NOFILE, &wanted) == 0 {
            limit = wanted;
        }
    }
    usize::try_from(limit.rlim_cur).unwrap_or(usize::MAX)
}

/// В Windows соединения не считаются открытыми файлами.
#[cfg(not(unix))]
fn raise_file_limit() -> usize {
    usize::MAX
}

impl Listener for Phones {
    type Io = PhoneSocket;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (PhoneSocket, SocketAddr) {
        loop {
            let (stream, addr) = Listener::accept(&mut self.listener).await;
            if let Some(seat) = self.seats.take(addr.ip()) {
                let socket = PhoneSocket { stream, idle: self.idle, sleep: Box::pin(tokio::time::sleep(self.idle)), _seat: seat };
                return (socket, addr);
            }
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }
}

pub struct PhoneSocket {
    stream: TcpStream,
    idle: Duration,
    sleep: Pin<Box<Sleep>>,
    _seat: Seat,
}

impl PhoneSocket {
    fn alive(&mut self) {
        let until = Instant::now() + self.idle;
        self.sleep.as_mut().reset(until);
    }
}

impl AsyncRead for PhoneSocket {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let read = Pin::new(&mut self.stream).poll_read(cx, buf);
        if read.is_ready() {
            self.alive();
        } else if self.sleep.as_mut().poll(cx).is_ready() {
            return Poll::Ready(Err(io::ErrorKind::TimedOut.into()));
        }
        read
    }
}

impl AsyncWrite for PhoneSocket {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<io::Result<usize>> {
        let written = Pin::new(&mut self.stream).poll_write(cx, buf);
        // Большая картинка по слабой сети: телефон молчит, но связь жива.
        if written.is_ready() {
            self.alive();
        }
        written
    }

    fn poll_write_vectored(mut self: Pin<&mut Self>, cx: &mut Context<'_>, bufs: &[io::IoSlice<'_>]) -> Poll<io::Result<usize>> {
        let written = Pin::new(&mut self.stream).poll_write_vectored(cx, bufs);
        if written.is_ready() {
            self.alive();
        }
        written
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn only_the_greedy_phone_is_refused() {
        let seats = Seats { counts: Arc::default(), crowd: 100 };
        let ip = |n: u8| IpAddr::from([192, 168, 0, n]);
        // Класс за одним адресом до наплыва помещается весь.
        let mut greedy: Vec<Seat> = (0..100).map(|_| seats.take(ip(1)).unwrap()).collect();
        assert!(seats.take(ip(1)).is_none());
        let honest: Vec<Seat> = (0..240).map(|n| seats.take(ip(2 + (n % 40) as u8)).unwrap()).collect();
        assert!(seats.take(ip(1)).is_none());
        greedy.truncate(50);
        assert!(seats.take(ip(1)).is_some());
        drop((greedy, honest));
        assert!(seats.counts().all == 0 && seats.counts().by_ip.is_empty());
    }

    #[test]
    fn several_greedy_phones_leave_room_for_others() {
        let seats = Seats { counts: Arc::default(), crowd: 500 };
        let ip = |n: usize| IpAddr::from([192, 168, 0, n as u8]);
        let greedy: Vec<Seat> = (0..10_000).filter_map(|n| seats.take(ip(n % 10))).collect();
        assert_eq!(greedy.len(), 1500);
        assert!((0..40).all(|n| (0..7).all(|_| seats.take(ip(50 + n)).map(std::mem::forget).is_some())));
    }

    #[tokio::test]
    async fn silent_connection_is_closed_and_frees_its_place() {
        let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = tcp.local_addr().unwrap();
        let phones = listener(tcp, 1, Duration::from_millis(300));
        let app = axum::Router::new().route("/", axum::routing::get(|axum::extract::ConnectInfo(a): axum::extract::ConnectInfo<SocketAddr>| async move { a.ip().to_string() }));
        tokio::spawn(async move { axum::serve(phones, app.into_make_service_with_connect_info::<SocketAddr>()).await });

        let silent = std::net::TcpStream::connect(addr).unwrap();
        let url = format!("http://{addr}/");
        // Место одно, и его держит молчащий.
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(reqwest::get(&url).await.is_err());
        for _ in 0..50 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if let Ok(res) = reqwest::get(&url).await {
                assert_eq!(res.text().await.unwrap(), "127.0.0.1");
                drop(silent);
                return;
            }
        }
        panic!("место не освободилось");
    }

    #[cfg(unix)]
    #[test]
    fn enough_connections_for_a_class() {
        assert!(raise_file_limit() >= 1024);
    }
}
