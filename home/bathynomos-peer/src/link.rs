//! The packets of two linked games, between two devices.
//!
//! They follow the answer to [`Request::Link`](crate::Request::Link) in its stream, both ways:
//! the size of each on four bytes, big-endian, then its bytes. The link lasts as long as the
//! stream.

use std::future::Future;

use quinn::{RecvStream, SendStream};
use tokio::sync::mpsc;

use crate::wire::{self, WireError};

/// Bytes of a packet at most: 64 KiB of data and its header (`protocols/game-link.md`).
pub const PACKET_LIMIT: usize = (64 << 10) + 4;

/// Packets that wait each way at most. Whoever sends waits beyond, so that a game that is not
/// followed learns it from its own socket.
const PACKETS: usize = 16;

/// Before everything else that goes to the same device.
const PRIORITY: i32 = 1;

/// One end of a link. What an end sent before it was dropped still arrives, then the other
/// receives nothing more.
pub struct LinkEnd {
    pub sender: mpsc::Sender<Vec<u8>>,
    pub receiver: mpsc::Receiver<Vec<u8>>,
}

impl LinkEnd {
    /// Two ends, each of which receives what the other sends.
    pub fn pair() -> (Self, Self) {
        let (to_other, from_one) = mpsc::channel(PACKETS);
        let (to_one, from_other) = mpsc::channel(PACKETS);
        let one = Self {
            sender: to_other,
            receiver: from_other,
        };
        let other = Self {
            sender: to_one,
            receiver: from_one,
        };
        (one, other)
    }
}

/// Runs the two ways of a link until one has nothing more to pass on, which it says with `Some`.
/// One that ends with `None` has lost whoever it passes packets to; the last ones that come from
/// there are still to be passed on the other way.
pub async fn both_ways<T>(
    one: impl Future<Output = Option<T>>,
    other: impl Future<Output = Option<T>>,
) -> Option<T> {
    tokio::pin!(one, other);
    tokio::select! {
        end = &mut one => match end {
            Some(end) => Some(end),
            None => other.await,
        },
        end = &mut other => match end {
            Some(end) => Some(end),
            None => one.await,
        },
    }
}

/// Carries packets between `end` and another device until one of them leaves.
pub(crate) async fn carry(
    end: LinkEnd,
    sending: &mut SendStream,
    receiving: &mut RecvStream,
) -> Result<(), WireError> {
    sending.set_priority(PRIORITY).map_err(WireError::lost)?;
    let LinkEnd {
        sender,
        mut receiver,
    } = end;
    let leaving = async {
        while let Some(packet) = receiver.recv().await {
            let size = u32::try_from(packet.len()).unwrap_or(u32::MAX);
            let framed = [&size.to_be_bytes(), &packet[..]].concat();
            if sending.write_all(&framed).await.is_err() {
                return None;
            }
        }
        Some(Ok(()))
    };
    let arriving = async {
        loop {
            match receive(receiving).await {
                Ok(packet) => sender.send(packet).await.ok()?,
                // The other device left.
                Err(WireError::Lost(_)) => return Some(Ok(())),
                Err(error) => return Some(Err(error)),
            }
        }
    };
    both_ways(leaving, arriving).await.unwrap_or(Ok(()))
}

async fn receive(stream: &mut RecvStream) -> Result<Vec<u8>, WireError> {
    let size = wire::receive_size(stream, PACKET_LIMIT).await?;
    wire::receive_bytes(stream, size).await
}
