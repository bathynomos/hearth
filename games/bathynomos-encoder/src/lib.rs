//! Encodes the pictures of a game in H.264, one at a time: each one that goes in comes out
//! before the next, for a screen that waits for it
//! ([ADR 0047](../../../docs/adr/0047-a-phone-as-second-screen.md)).
//!
//! The stream is what every browser decodes: the constrained baseline profile, where no picture
//! refers to a later one, nor past a key one. The colours are those of BT.709 in the narrow
//! range at every size, with half of the colour samples each way, at the left one of the two
//! pixels that they are for. The stream says so, but a decoder that does not read it has to
//! know: many take BT.601 for small pictures.

mod convert;
mod processor;

pub use processor::Encoder;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// By its number, as OpenH264 has no words.
    #[error("OpenH264 failed: {0}")]
    OpenH264(i32),
    /// Odd, or outside of what the encoder takes.
    #[error("pictures of {0}x{1} cannot be encoded")]
    Size(u32, u32),
    #[error("{0} pictures a second cannot be encoded")]
    Rate(u32),
    #[error("the picture is shorter than its size")]
    Source,
    #[error("no picture came out of the encoder")]
    NoPicture,
}

/// What a stream is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Width and height, both even: a colour sample is for two pixels each way.
    pub size: (u32, u32),
    /// Pictures a second, at most: the bits are shared out for that many.
    pub rate: u32,
    /// Bits a second, held between 10,000 and 100 million.
    pub bit_rate: u32,
}

/// A picture in memory, of the size of the settings: B, G, R and an ignored byte for each
/// pixel, line after line.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    /// Up to the last pixel of the last line, at least.
    pub pixels: &'a [u8],
    /// Bytes from the start of a line to that of the next one.
    pub pitch: usize,
}

/// An encoded picture.
#[derive(Clone, Debug)]
pub struct Encoded {
    /// In the format of Annex B.
    pub data: Vec<u8>,
    /// Whether it is drawn from itself alone, with its parameters in `data`.
    pub key: bool,
}

impl Source<'_> {
    /// Whether it has a whole picture of `size`.
    fn holds(&self, (width, height): (u32, u32)) -> bool {
        let line = 4 * width as usize;
        let before = self.pitch.checked_mul(height as usize - 1);
        let length = before.and_then(|before| before.checked_add(line));
        self.pitch >= line && length.is_some_and(|length| self.pixels.len() >= length)
    }
}
