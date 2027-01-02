//! The socket of a game, whose packets cross the network (`protocols/game-link.md`).

use std::io;
use std::os::fd::OwnedFd;

use async_io::Async;
use bathynomos_peer::{LinkEnd, PACKET_LIMIT, both_ways};
use rustix::io::retry_on_intr;
use rustix::net::{RecvFlags, SendFlags, recv, send};

/// Passes packets between `socket` and the end that it returns, until one of them is closed.
/// Called on the runtime.
pub(super) fn join(socket: OwnedFd) -> io::Result<LinkEnd> {
    let socket = Async::new(socket)?;
    let (own, end) = LinkEnd::pair();
    tokio::spawn(async move {
        let LinkEnd {
            sender,
            mut receiver,
        } = own;
        let leaving = async {
            let mut buffer = vec![0; PACKET_LIMIT];
            while let Some(packet) = next(&socket, &mut buffer).await {
                sender.send(packet).await.ok()?;
            }
            Some(())
        };
        let arriving = async {
            while let Some(packet) = receiver.recv().await {
                give(&socket, &packet).await.ok()?;
            }
            Some(())
        };
        both_ways(leaving, arriving).await;
    });
    Ok(end)
}

/// The next packet of the game, none once it left.
async fn next(socket: &Async<OwnedFd>, buffer: &mut [u8]) -> Option<Vec<u8>> {
    let flags = RecvFlags::DONTWAIT | RecvFlags::TRUNC;
    let received = socket
        .read_with(|socket| Ok(retry_on_intr(|| recv(socket, &mut *buffer, flags))?))
        .await;
    match received {
        Ok((_, 0)) => None,
        // The size of the whole packet, also of one that does not fit.
        Ok((_, size)) => {
            let packet = buffer.get(..size);
            if packet.is_none() {
                tracing::warn!(size, "a game sends a packet that is too large");
            }
            packet.map(<[u8]>::to_vec)
        }
        Err(error) => {
            tracing::debug!(%error, "a linked game left");
            None
        }
    }
}

/// Waits until the game has room for `packet`.
async fn give(socket: &Async<OwnedFd>, packet: &[u8]) -> io::Result<()> {
    let flags = SendFlags::DONTWAIT | SendFlags::NOSIGNAL;
    socket
        .write_with(|socket| Ok(retry_on_intr(|| send(socket, packet, flags))?))
        .await
        .map(drop)
}
