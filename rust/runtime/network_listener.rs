//! The network listener: one port that answers TLS from anywhere and plain HTTP from this computer alone.
//!
//! The first byte tells them apart (a TLS handshake record starts with 0x16, no HTTP request does). Reading it, and the
//! handshake, happen in a task of each connection's own and within [`OPENING`], so that a client that says nothing holds
//! up nobody and does not stay. Live connections are capped, upgraded WebSockets, idle keep-alive sockets and the ones
//! still opening included.
//!
//! Refusing plain HTTP from elsewhere keeps a proxy or a client from using it by mistake; it is not what protects a
//! device, which must refuse to speak it (whoever is in the middle can speak TLS to this port). And "this computer" is
//! the address a connection comes from: a tunnel or a proxy that runs here arrives from loopback too.

use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use axum::serve::Listener;
use rustls::ServerConfig;
use serde_json::json;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, OwnedSemaphorePermit, Semaphore};
use tokio_rustls::{server::TlsStream, TlsAcceptor};

use crate::error::CoreError;
use crate::messages::{render, LocalizedMessage};

pub(super) const MAX_CONNECTIONS: usize = 256;
/// How long a connection may take to say its first byte and finish its handshake.
const OPENING: Duration = Duration::from_secs(10);
/// The content type of a TLS handshake record, the first byte of a ClientHello.
const TLS_HANDSHAKE: u8 = 0x16;

pub(super) struct NetworkListener {
    tcp: TcpListener,
    tls: TlsAcceptor,
    permits: Arc<Semaphore>,
    opened: mpsc::Receiver<(NetworkStream, SocketAddr)>,
    opening: mpsc::Sender<(NetworkStream, SocketAddr)>,
    logged: Option<Instant>,
}

impl NetworkListener {
    pub(super) fn new(tcp: TcpListener, tls: Arc<ServerConfig>) -> Self {
        let (opening, opened) = mpsc::channel(MAX_CONNECTIONS);
        Self {
            tcp,
            tls: TlsAcceptor::from(tls),
            permits: Arc::new(Semaphore::new(MAX_CONNECTIONS)),
            opened,
            opening,
            logged: None,
        }
    }

    /// Opens `stream` in a task of its own, or closes it when there is no slot for it.
    fn open(&mut self, stream: TcpStream, peer: SocketAddr) {
        let Ok(permit) = self.permits.clone().try_acquire_owned() else {
            // Accept and close excess sockets so the server stays responsive when slots free up.
            drop(stream);
            if self
                .logged
                .is_none_or(|last| last.elapsed() >= Duration::from_secs(60))
            {
                tracing::warn!(
                    error.type = CoreError::ConnectionLimit.code(),
                    max = MAX_CONNECTIONS,
                    "too many connections are open, so new ones are closed until some end"
                );
                self.logged = Some(Instant::now());
            }
            return;
        };
        let (tls, opening) = (self.tls.clone(), self.opening.clone());
        tokio::spawn(async move {
            let wire = tokio::time::timeout(OPENING, opened(stream, peer, tls)).await;
            if let Ok(Ok(Some(wire))) = wire {
                let stream = NetworkStream {
                    wire,
                    _permit: permit,
                };
                let _ = opening.send((stream, peer)).await;
            }
        });
    }
}

/// The connection ready for HTTP: its handshake done, or plain from this computer. `None` when it was refused.
async fn opened(
    mut stream: TcpStream,
    peer: SocketAddr,
    tls: TlsAcceptor,
) -> io::Result<Option<Wire>> {
    let mut first = [0u8; 1];
    if stream.peek(&mut first).await? == 0 {
        return Ok(None);
    }
    if first[0] == TLS_HANDSHAKE {
        return Ok(Some(Wire::Tls(Box::new(tls.accept(stream).await?))));
    }
    // An IPv4 peer of a dual-stack socket arrives as an IPv6 address that maps it.
    if peer.ip().to_canonical().is_loopback() {
        return Ok(Some(Wire::Plain(stream)));
    }
    refuse(&mut stream).await?;
    Ok(None)
}

/// Says why to an HTTP client, whatever it asked for.
async fn refuse(stream: &mut TcpStream) -> io::Result<()> {
    let key = "request.encryption_required";
    let body =
        json!({"detail": render(&LocalizedMessage::new(key), "en"), "error": key}).to_string();
    let answer = format!(
        "HTTP/1.1 403 Forbidden\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    // Closing with bytes unread would reset the connection before the client read the answer.
    let mut asked = [0u8; 4096];
    let _ = stream.read(&mut asked).await?;
    stream.write_all(answer.as_bytes()).await?;
    stream.shutdown().await
}

impl Listener for NetworkListener {
    type Io = NetworkStream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            tokio::select! {
                // Never `None`: this listener holds a sender.
                Some(opened) = self.opened.recv() => return opened,
                (stream, peer) = <TcpListener as Listener>::accept(&mut self.tcp) => self.open(stream, peer),
            }
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.tcp.local_addr()
    }
}

enum Wire {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

pub(super) struct NetworkStream {
    wire: Wire,
    _permit: OwnedSemaphorePermit,
}

impl AsyncRead for NetworkStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match &mut self.wire {
            Wire::Plain(stream) => Pin::new(stream).poll_read(cx, buf),
            Wire::Tls(stream) => Pin::new(stream).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for NetworkStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match &mut self.wire {
            Wire::Plain(stream) => Pin::new(stream).poll_write(cx, buf),
            Wire::Tls(stream) => Pin::new(stream).poll_write(cx, buf),
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match &mut self.wire {
            Wire::Plain(stream) => Pin::new(stream).poll_flush(cx),
            Wire::Tls(stream) => Pin::new(stream).poll_flush(cx),
        }
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match &mut self.wire {
            Wire::Plain(stream) => Pin::new(stream).poll_shutdown(cx),
            Wire::Tls(stream) => Pin::new(stream).poll_shutdown(cx),
        }
    }
}

#[cfg(test)]
mod tests;
