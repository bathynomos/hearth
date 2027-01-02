//! The covers of the games of the other devices.
//!
//! ```text
//! <data>/home/covers/<digest>                small ones, one for each game of the lists
//! <data>/home/covers/full/<game>-<version>   the last ones that were shown larger
//! ```
//!
//! A device tells a small cover of each of its games, so that the page of all the games shows
//! while it is off. It is made once, from the cover of the game.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Cursor, Write as _};
use std::path::{Path, PathBuf};

use bathynomos_peer::{CoverSize, GameKey, PublicKey};
use bathynomos_save::Digest;
use png::{ColorType, Compression, Transformations};
use tracing::warn;
use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

use super::choices::create_durably;
use super::games::ElsewhereVersion;
use crate::cover::{ArtFormat, COVER_LIMIT, SIDE_LIMIT};
use crate::library::{Library, Result, lock, sync_dir};
use crate::saves::entries;
use crate::whole::read_whole;

/// The longest side of a small cover: a tile of the grid shows it on a screen of 1080 lines.
const SMALL_SIDE: u32 = 192;

/// Bytes of a small cover at most: three for each point, and room for what is around them.
const SMALL_LIMIT: u64 = 128 * 1024;

/// The full covers that are kept.
const MAX_FULL: usize = 64;

/// The covers that are asked of a device at once at most.
const MAX_ASKED: usize = 1000;

impl Library {
    /// A cover of a game of another device; `None` until it was received. The small one tells
    /// what the full one will be.
    pub fn home_cover(&self, game: &GameKey, size: CoverSize) -> Result<Option<PathBuf>> {
        let path = match size {
            CoverSize::Full => self.full_cover(game),
            CoverSize::Small => match self.listed_cover(game)? {
                Some(digest) => self.small_cover(&digest),
                None => return Ok(None),
            },
        };
        Ok(path.is_file().then_some(path))
    }

    /// The best cover that was received of a version.
    pub fn cover_elsewhere(&self, version: &ElsewhereVersion) -> Option<PathBuf> {
        let small = version.cover.map(|digest| self.small_cover(&digest));
        [Some(self.full_cover(&version.key)), small]
            .into_iter()
            .flatten()
            .find(|path| path.is_file())
    }

    /// The games of `device` whose small cover is not here yet.
    pub(super) fn lacking_covers(&self, device: &PublicKey) -> Result<Vec<GameKey>> {
        let mut lacking = Vec::new();
        let Some(list) = self.known_list(device)? else {
            return Ok(lacking);
        };
        let mut asked = BTreeSet::new();
        for game in list.games {
            let Some(cover) = game.cover else {
                continue;
            };
            if lacking.len() < MAX_ASKED
                && !self.small_cover(&cover).try_exists()?
                && asked.insert(cover)
            {
                lacking.push(game.key);
            }
        }
        Ok(lacking)
    }

    /// The bytes of a cover of a game that is here, or that another device told of.
    pub(super) fn cover(&self, key: &GameKey, size: CoverSize) -> Result<Option<Vec<u8>>> {
        let of_a_game_here = match size {
            CoverSize::Full => self
                .listed_here(key)?
                .then(|| self.game(&key.game))
                .transpose()?
                .flatten()
                .and_then(|game| game.cover),
            CoverSize::Small => None,
        };
        let path = match of_a_game_here {
            Some(path) => Some(path),
            None => self.home_cover(key, size)?,
        };
        Ok(match path {
            Some(path) => Some(read_whole(&path, COVER_LIMIT)?),
            None => None,
        })
    }

    /// Keeps a cover that another device sent. False for what is not that cover.
    pub(super) fn learn_cover(&self, key: &GameKey, size: CoverSize, image: &[u8]) -> Result<bool> {
        if ArtFormat::of(image).is_none() {
            return Ok(false);
        }
        let Some(listed) = self.listed_cover(key)? else {
            return Ok(false);
        };
        let path = match size {
            CoverSize::Small => {
                if image.len() as u64 > SMALL_LIMIT || Digest::of(image) != listed {
                    return Ok(false);
                }
                self.small_cover(&listed)
            }
            CoverSize::Full if image.len() as u64 > COVER_LIMIT => return Ok(false),
            CoverSize::Full => self.full_cover(key),
        };
        let _covers = lock(&self.home.covers);
        write_image(&path, image)?;
        if size == CoverSize::Full {
            self.limit_full_covers()?;
        }
        Ok(true)
    }

    /// Makes the small cover of a game that is here, and returns its digest. `None` for a game
    /// without one, or whose cover cannot be read. The caller holds the lock of the covers until
    /// the digest is noted.
    pub(super) fn make_small_cover(&self, cover: Option<PathBuf>) -> Result<Option<Digest>> {
        let Some(cover) = cover else {
            return Ok(None);
        };
        let image = match read_whole(&cover, COVER_LIMIT) {
            Ok(image) => image,
            Err(error) => {
                warn!(path = %cover.display(), %error, "a game is listed without its cover");
                return Ok(None);
            }
        };
        let Some(small) = reduced(&image) else {
            warn!(path = %cover.display(), "a cover cannot be made smaller");
            return Ok(None);
        };
        let digest = Digest::of(&small);
        let path = self.small_cover(&digest);
        if !path.try_exists()? {
            write_image(&path, &small)?;
        }
        Ok(Some(digest))
    }

    /// Deletes the small covers that are of no game that is known.
    pub(super) fn tidy_covers(&self) -> Result<()> {
        let _covers = lock(&self.home.covers);
        let known: BTreeSet<_> = self
            .known_covers()?
            .iter()
            .map(|cover| self.small_cover(cover))
            .collect();
        for entry in entries(&self.covers_dir())? {
            if entry.file_type()?.is_file() && !known.contains(&entry.path()) {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    fn limit_full_covers(&self) -> Result<()> {
        let mut covers = Vec::new();
        for entry in entries(&self.covers_dir().join("full"))? {
            covers.push((entry.metadata()?.modified()?, entry.path()));
        }
        covers.sort();
        let extra = covers.len().saturating_sub(MAX_FULL);
        for (_, path) in covers.into_iter().take(extra) {
            fs::remove_file(path)?;
        }
        Ok(())
    }

    pub(super) fn covers_dir(&self) -> PathBuf {
        self.home.directory.join("covers")
    }

    fn small_cover(&self, digest: &Digest) -> PathBuf {
        self.covers_dir().join(digest.to_string())
    }

    fn full_cover(&self, game: &GameKey) -> PathBuf {
        let name = format!("{}-{}", game.game, game.version);
        self.covers_dir().join("full").join(name)
    }
}

/// Writes an image whole or not at all, durably: the record of a game names its small cover,
/// and an empty one that a power cut left would pass for the cover ever after.
fn write_image(path: &Path, image: &[u8]) -> io::Result<()> {
    let directory = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    create_durably(directory)?;
    let beside = path.with_extension("new");
    let mut file = File::create(&beside)?;
    file.write_all(image)?;
    file.sync_all()?;
    fs::rename(beside, path)?;
    sync_dir(directory)
}

/// An image as rows of points of three bytes: red, green and blue.
struct Points {
    width: usize,
    height: usize,
    bytes: Vec<u8>,
}

/// A cover no larger than a tile, as a PNG image; `None` when it cannot be read.
fn reduced(image: &[u8]) -> Option<Vec<u8>> {
    let art = ArtFormat::of(image)?;
    let points = match art {
        ArtFormat::Png => read_png(image),
        ArtFormat::Jpeg => read_jpeg(image),
    }?;
    let small = scaled(&points)?;
    let mut png = Vec::new();
    let (width, height) = (
        u32::try_from(small.width).ok()?,
        u32::try_from(small.height).ok()?,
    );
    let mut encoder = png::Encoder::new(&mut png, width, height);
    encoder.set_color(ColorType::Rgb);
    encoder.set_compression(Compression::High);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&small.bytes).ok()?;
    writer.finish().ok()?;
    Some(png)
}

fn read_png(image: &[u8]) -> Option<Points> {
    let mut decoder = png::Decoder::new(Cursor::new(image));
    decoder.set_transformations(Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut bytes = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut bytes).ok()?;
    bytes.truncate(frame.buffer_size());
    let bytes = match frame.color_type {
        ColorType::Rgb => bytes,
        // What is behind a transparent point is dark, as the background of a tile.
        ColorType::Rgba => bytes
            .as_chunks()
            .0
            .iter()
            .flat_map(|[red, green, blue, alpha]| {
                [red, green, blue].map(|value| over_black(*value, *alpha))
            })
            .collect(),
        ColorType::Grayscale => bytes.iter().flat_map(|gray| [*gray; 3]).collect(),
        ColorType::GrayscaleAlpha => bytes
            .as_chunks()
            .0
            .iter()
            .flat_map(|[gray, alpha]| [over_black(*gray, *alpha); 3])
            .collect(),
        ColorType::Indexed => return None,
    };
    points(frame.width as usize, frame.height as usize, bytes)
}

fn over_black(value: u8, alpha: u8) -> u8 {
    u8::try_from(u16::from(value) * u16::from(alpha) / 255).unwrap_or(u8::MAX)
}

fn read_jpeg(image: &[u8]) -> Option<Points> {
    let options = DecoderOptions::default()
        .set_max_width(SIDE_LIMIT as usize)
        .set_max_height(SIDE_LIMIT as usize)
        .jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(image), options);
    let bytes = decoder.decode().ok()?;
    let info = decoder.info()?;
    points(info.width.into(), info.height.into(), bytes)
}

fn points(width: usize, height: usize, bytes: Vec<u8>) -> Option<Points> {
    let is_whole = width > 0 && height > 0 && bytes.len() == width * height * 3;
    is_whole.then_some(Points {
        width,
        height,
        bytes,
    })
}

/// The image with its longest side at most [`SMALL_SIDE`]. Each point is the mean of those it
/// stands for, which is enough to make an image smaller.
fn scaled(image: &Points) -> Option<Points> {
    let longest = image.width.max(image.height);
    let side = longest.min(SMALL_SIDE as usize);
    let small = |length: usize| (length * side / longest).max(1);
    let (width, height) = (small(image.width), small(image.height));
    let mut bytes = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        let rows = y * image.height / height..((y + 1) * image.height).div_ceil(height);
        for x in 0..width {
            let columns = x * image.width / width..((x + 1) * image.width).div_ceil(width);
            let mut sums = [0u64; 3];
            for row in rows.clone() {
                let start = (row * image.width + columns.start) * 3;
                for point in image.bytes.get(start..start + columns.len() * 3)?.chunks(3) {
                    for (sum, value) in sums.iter_mut().zip(point) {
                        *sum += u64::from(*value);
                    }
                }
            }
            let count = (rows.len() * columns.len()) as u64;
            bytes.extend(sums.map(|sum| u8::try_from(sum / count).unwrap_or(u8::MAX)));
        }
    }
    points(width, height, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

    fn png(width: u32, height: u32, color: ColorType, bytes: &[u8]) -> io::Result<Vec<u8>> {
        let mut image = Vec::new();
        let mut encoder = png::Encoder::new(&mut image, width, height);
        encoder.set_color(color);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(bytes)?;
        writer.finish()?;
        Ok(image)
    }

    #[test]
    fn a_small_cover_keeps_the_shape_and_the_colours() -> TestResult {
        let (width, height) = (600, 900);
        let half = |x: usize| if x < 300 { [200, 0, 0] } else { [0, 0, 100] };
        let bytes: Vec<u8> = (0..height)
            .flat_map(|_| (0..width as usize).flat_map(half))
            .collect();
        let small = reduced(&png(width, height, ColorType::Rgb, &bytes)?).ok_or("none")?;
        assert!(small.len() as u64 <= SMALL_LIMIT);
        let small = read_png(&small).ok_or("no image")?;
        assert_eq!((small.width, small.height), (128, 192));
        assert_eq!(small.bytes[..3], [200, 0, 0]);
        assert_eq!(small.bytes[small.bytes.len() - 3..], [0, 0, 100]);
        Ok(())
    }

    #[test]
    fn an_image_that_is_small_stays_as_large_and_any_colour_is_read() -> TestResult {
        for (color, bytes, first) in [
            (ColorType::Grayscale, vec![7, 9], [7, 7, 7]),
            (ColorType::GrayscaleAlpha, vec![200, 0, 9, 255], [0, 0, 0]),
            (ColorType::Rgba, vec![1, 2, 3, 255, 9, 9, 9, 0], [1, 2, 3]),
        ] {
            let small = reduced(&png(2, 1, color, &bytes)?).ok_or("none")?;
            let small = read_png(&small).ok_or("no image")?;
            assert_eq!((small.width, small.height), (2, 1));
            assert_eq!(small.bytes[..3], first);
        }
        Ok(())
    }

    #[test]
    fn noise_makes_no_small_cover_over_the_limit() -> TestResult {
        let mut value = 1u32;
        let bytes: Vec<u8> = (0..400 * 400 * 3)
            .map(|_| {
                value = value.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (value >> 24) as u8
            })
            .collect();
        let small = reduced(&png(400, 400, ColorType::Rgb, &bytes)?).ok_or("none")?;
        assert!(small.len() as u64 <= SMALL_LIMIT, "{}", small.len());
        Ok(())
    }

    #[test]
    fn a_damaged_image_makes_none() -> TestResult {
        let image = png(2, 2, ColorType::Rgb, &[1; 12])?;
        assert!(reduced(&image[..image.len() - 20]).is_none());
        assert!(reduced(b"\xff\xd8\xff").is_none());
        Ok(())
    }
}
