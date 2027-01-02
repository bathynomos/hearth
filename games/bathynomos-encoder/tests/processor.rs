//! What the processor encodes, by the stream alone.

mod scene;

use std::time::Duration;

use anyhow::Result;
use bathynomos_encoder::{Encoded, Encoder, Error, Settings, Source};

const SETTINGS: Settings = Settings {
    size: (640, 360),
    rate: 30,
    bit_rate: 2_000_000,
};

/// Encodes the pictures of these numbers, at the rate of the settings.
fn film(
    encoder: &mut Encoder,
    settings: &Settings,
    numbers: std::ops::Range<usize>,
) -> Result<Vec<Encoded>> {
    numbers
        .map(|number| {
            let picture = scene::draw(settings.size, number);
            let source = Source {
                pixels: &picture.pixels,
                pitch: picture.pitch,
            };
            let time = Duration::from_secs(1) * number as u32 / settings.rate;
            Ok(encoder.encode(&source, time, false)?)
        })
        .collect()
}

fn keys(pictures: &[Encoded]) -> Vec<usize> {
    let keys = pictures
        .iter()
        .enumerate()
        .filter(|(_, picture)| picture.key);
    keys.map(|(number, _)| number).collect()
}

fn bits_a_second(pictures: &[Encoded]) -> f64 {
    let bytes: usize = pictures.iter().map(|picture| picture.data.len()).sum();
    8.0 * bytes as f64 * f64::from(SETTINGS.rate) / pictures.len() as f64
}

#[test]
fn only_the_first_picture_is_a_key_one() -> Result<()> {
    let mut encoder = Encoder::new(&SETTINGS)?;
    assert_eq!(keys(&film(&mut encoder, &SETTINGS, 0..100)?), [0]);
    Ok(())
}

#[test]
fn the_stream_keeps_to_its_bit_rate_and_follows_a_new_one() -> Result<()> {
    let mut encoder = Encoder::new(&SETTINGS)?;
    film(&mut encoder, &SETTINGS, 0..30)?;
    let near = |pictures: &[Encoded], bit_rate: u32| {
        let ratio = bits_a_second(pictures) / f64::from(bit_rate);
        assert!((0.8..1.2).contains(&ratio), "{ratio} times {bit_rate}");
    };
    near(&film(&mut encoder, &SETTINGS, 30..120)?, SETTINGS.bit_rate);
    let mut last = 120;
    for bit_rate in [600_000, 4_000_000] {
        encoder.set_bit_rate(bit_rate)?;
        let pictures = film(&mut encoder, &SETTINGS, last..last + 120)?;
        near(&pictures[30..], bit_rate);
        assert!(keys(&pictures).is_empty(), "the stream started again");
        last += 120;
    }

    // More than the level that the encoder chose for the size allows, and than it can use.
    encoder.set_bit_rate(15_000_000)?;
    let pictures = film(&mut encoder, &SETTINGS, last..last + 30)?;
    assert!(keys(&pictures).is_empty(), "the stream started again");
    Ok(())
}

#[test]
fn any_bit_rate_is_held_to_what_openh264_takes() -> Result<()> {
    for size in [(16, 16), (640, 360), (3840, 2160)] {
        for bit_rate in [0, u32::MAX] {
            let settings = Settings {
                size,
                bit_rate,
                ..SETTINGS
            };
            let mut encoder = Encoder::new(&settings)?;
            film(&mut encoder, &settings, 0..1)?;
            encoder.set_bit_rate(u32::MAX - bit_rate)?;
            film(&mut encoder, &settings, 1..2)?;
        }
    }
    Ok(())
}

/// Coloured noise, which takes more room than the pixels do.
#[test]
fn a_picture_that_cannot_be_encoded_ends_no_stream() -> Result<()> {
    let settings = Settings {
        bit_rate: 20_000_000,
        ..SETTINGS
    };
    let mut encoder = Encoder::new(&settings)?;
    let pitch = 4 * settings.size.0 as usize;
    let flat = vec![0x80; pitch * settings.size.1 as usize];
    let mut state = 1_u32;
    let noise: Vec<u8> = flat
        .iter()
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            if state >> 31 == 0 { 0 } else { 255 }
        })
        .collect();
    let mut encode = |pixels: &[u8], number: u32| {
        let time = Duration::from_secs(1) * number / settings.rate;
        encoder.encode(&Source { pixels, pitch }, time, false)
    };
    for number in 0..30 {
        encode(&flat, number)?;
    }
    let error = encode(&noise, 30).err();
    assert!(matches!(error, Some(Error::OpenH264(_))), "{error:?}");
    assert!(encode(&flat, 31)?.key);
    assert!(!encode(&flat, 32)?.key);

    // At the last bit rate that was asked for.
    encoder.set_bit_rate(SETTINGS.bit_rate)?;
    let noisy = Source {
        pixels: &noise,
        pitch,
    };
    assert!(
        encoder
            .encode(&noisy, Duration::from_secs(2), true)
            .is_err()
    );
    let pictures = film(&mut encoder, &settings, 90..210)?;
    let ratio = bits_a_second(&pictures[30..]) / f64::from(SETTINGS.bit_rate);
    assert!((0.8..1.2).contains(&ratio), "{ratio}");
    Ok(())
}

#[test]
fn what_cannot_be_encoded_is_refused() -> Result<()> {
    let refused = |settings: Settings| Encoder::new(&settings).err();
    for size in [
        (641, 360),
        (640, 361),
        (0, 360),
        (640, 0),
        (14, 14),
        (640, 14),
        (3842, 2160),
        (2162, 2162),
    ] {
        let error = refused(Settings { size, ..SETTINGS });
        assert!(
            matches!(error, Some(Error::Size(..))),
            "{size:?}: {error:?}"
        );
    }
    for rate in [0, 120] {
        let error = refused(Settings { rate, ..SETTINGS });
        assert!(matches!(error, Some(Error::Rate(_))), "{rate}: {error:?}");
    }

    let mut encoder = Encoder::new(&SETTINGS)?;
    let picture = scene::draw(SETTINGS.size, 0);
    let mut encode = |source| encoder.encode(&source, Duration::ZERO, false).err();
    let last_line = picture.pitch * 359 + 4 * 640;
    for (length, pitch) in [(last_line - 1, picture.pitch), (last_line, 4 * 640 - 1)] {
        let error = encode(Source {
            pixels: &picture.pixels[..length],
            pitch,
        });
        assert!(matches!(error, Some(Error::Source)), "{error:?}");
    }
    let error = encode(Source {
        pixels: &picture.pixels[..last_line],
        pitch: picture.pitch,
    });
    assert!(error.is_none(), "{error:?}");
    Ok(())
}
