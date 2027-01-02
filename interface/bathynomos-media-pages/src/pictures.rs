//! The pictures that the views ask for, read on other threads: the covers of the titles
//! and the pages of the books.

#![allow(unsafe_code)]

use std::collections::HashMap;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use bathynomos_film_core::thumbnails::Thumbnails;
use bathynomos_kit::readers::{Count, Read, Readers};
use bathynomos_media::source::Source;
use bathynomos_media::title::{Id, Picture};
use bathynomos_reader_core::gallery::{self, Gallery};
use bathynomos_reader_core::picture;
use bathynomos_reader_core::room::Room;
use cxx::UniquePtr;
use cxx_qt_lib::{QQmlEngine, QString};
use tracing::warn;

const PROVIDER: &str = "media";
/// That of the small pictures of the films.
pub const MOMENTS: &str = "moments";
/// Of the covers that were shown, so that scrolling back reads none again.
const MEMORY: usize = 64 << 20;
/// For those that are read here, in bytes.
const ROOM: u64 = 64 << 20;
/// As wide as one is ever drawn, in pixels.
const WIDEST: u32 = 1920;
const READERS: Count = Count {
    threads: 3,
    others: 3,
    ahead: 0,
};

#[cxx::bridge(namespace = "bathynomos::media")]
mod ffi {
    // SAFETY: declared with the header that defines them; the engine owns what
    // `providePictures` gives it.
    unsafe extern "C++" {
        include!("bathynomos-media-pages/pictures.h");
        #[namespace = ""]
        type QQmlEngine = cxx_qt_lib::QQmlEngine;
        #[namespace = ""]
        type QString = cxx_qt_lib::QString;

        #[rust_name = "provide_pictures"]
        fn providePictures(
            engine: Pin<&mut QQmlEngine>,
            name: &QString,
            memory: usize,
            pictures: Box<Pictures>,
        );

        type Reply;
        fn wanted(self: &Reply) -> bool;
        #[rust_name = "finish_file"]
        fn finishFile(self: Pin<&mut Reply>, file: &[u8]);
        #[rust_name = "finish_pixels"]
        fn finishPixels(self: Pin<&mut Reply>, width: u32, height: u32, pixels: &[u8]);
    }

    extern "Rust" {
        type Pictures;
        /// Called from any thread.
        fn read(self: &Pictures, address: &str, reply: UniquePtr<Reply>);
    }
}

// SAFETY: it only holds a QPromise, which any one thread may fulfil, and a size.
unsafe impl Send for ffi::Reply {}

/// The pictures of the titles by the numbers that stand for them in their addresses. Another
/// version of one has another number.
#[derive(Debug, Default)]
pub struct Addresses {
    pictures: Vec<(Id, Picture)>,
    places: HashMap<(Id, Picture, String), usize>,
}

impl Addresses {
    pub fn of(&mut self, id: &Id, picture: Picture, version: &str) -> String {
        let key = (id.clone(), picture, version.to_owned());
        let place = *self.places.entry(key).or_insert_with(|| {
            self.pictures.push((id.clone(), picture));
            self.pictures.len() - 1
        });
        format!("image://{PROVIDER}/{place}")
    }

    fn picture(&self, address: &str) -> Option<&(Id, Picture)> {
        self.pictures.get(address.parse::<usize>().ok()?)
    }
}

struct Asked {
    id: Id,
    picture: Picture,
    reply: UniquePtr<ffi::Reply>,
}

struct OfSource {
    source: Arc<dyn Source>,
    room: Room,
}

/// What Qt does not read by itself.
fn is_webp(file: &[u8]) -> bool {
    file.starts_with(b"RIFF") && file.get(8..12) == Some(b"WEBP")
}

impl Read for OfSource {
    type Asked = Asked;
    type Ahead = ();

    fn is_first(_: &Asked) -> bool {
        false
    }

    fn is_wanted(asked: &Asked) -> bool {
        asked.reply.as_ref().is_some_and(ffi::Reply::wanted)
    }

    fn answer(&self, mut asked: Asked) {
        // A reply that is dropped is one without a picture.
        let file = self.source.picture(&asked.id, asked.picture);
        let (Some(file), Some(reply)) = (file, asked.reply.as_mut()) else {
            return;
        };
        if !is_webp(&file) {
            return reply.finish_file(&file);
        }
        let read = picture::decode(&file, &self.room);
        let read = read.and_then(|(read, _)| picture::fit(&read, WIDEST));
        match read {
            Ok(read) => {
                let pixels = read.rows(0, read.height);
                reply.finish_pixels(read.width, read.height, &pixels);
            }
            Err(error) => warn!(%error, "a cover is not read"),
        }
    }

    fn prepare(&self, (): ()) {}
}

type Find = dyn Fn(&str, UniquePtr<ffi::Reply>) + Send + Sync;

struct Pictures(Box<Find>);

impl Pictures {
    fn read(&self, address: &str, reply: UniquePtr<ffi::Reply>) {
        (self.0)(address, reply);
    }
}

/// Has the views of this engine find the covers of `source` at these addresses.
pub fn provide_covers(
    engine: Pin<&mut QQmlEngine>,
    source: Arc<dyn Source>,
    addresses: Arc<Mutex<Addresses>>,
) -> io::Result<()> {
    let of_source = OfSource {
        source,
        room: Room::new(ROOM, READERS.threads, ROOM),
    };
    let readers = Readers::open(of_source, READERS)?;
    let find = move |address: &str, reply| {
        let addresses = addresses.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((id, picture)) = addresses.picture(address).cloned() {
            readers.ask(Asked { id, picture, reply });
        }
    };
    let covers = Box::new(Pictures(Box::new(find)));
    ffi::provide_pictures(engine, &QString::from(PROVIDER), MEMORY, covers);
    Ok(())
}

/// A view that waits for the page of a book.
struct Waiting(UniquePtr<ffi::Reply>);

impl gallery::Reply for Waiting {
    fn is_wanted(&self) -> bool {
        self.0.as_ref().is_some_and(ffi::Reply::wanted)
    }

    fn finish(mut self: Box<Self>, width: u32, height: u32, pixels: &[u8]) {
        if let Some(reply) = self.0.as_mut() {
            reply.finish_pixels(width, height, pixels);
        }
    }
}

/// Has the views of this engine find the pages of the books, which the gallery keeps
/// itself.
pub fn provide_pages(engine: Pin<&mut QQmlEngine>, gallery: Arc<Gallery>) {
    let find = move |address: &str, reply| match address.parse() {
        Ok(asked) => gallery.show(asked, Box::new(Waiting(reply))),
        Err(error) => warn!(%error, address, "a picture is missing"),
    };
    let pages = Box::new(Pictures(Box::new(find)));
    ffi::provide_pictures(engine, &QString::from(gallery::PROVIDER), 0, pages);
}

/// Has the views of this engine find the small pictures of the film of this number at
/// `<number>-<place>`.
pub fn provide_moments(engine: Pin<&mut QQmlEngine>, moments: Arc<Mutex<(u64, Arc<Thumbnails>)>>) {
    let find = move |address: &str, mut reply: UniquePtr<ffi::Reply>| {
        let (film, moments) = &*moments.lock().unwrap_or_else(PoisonError::into_inner);
        let (of, place) = address.split_once('-').unwrap_or_default();
        let is_of_film = of.parse().is_ok_and(|of: u64| of == *film);
        let moment = place.parse().ok().filter(|_| is_of_film);
        let moment = moment.and_then(|place| moments.get(place));
        if let (Some(moment), Some(reply)) = (moment, reply.as_mut()) {
            reply.finish_file(&moment.jpeg);
        }
    };
    let moments = Box::new(Pictures(Box::new(find)));
    ffi::provide_pictures(engine, &QString::from(MOMENTS), 0, moments);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_stands_for_one_picture() {
        let mut addresses = Addresses::default();
        let [film, album] = [Id::Film("1".to_owned()), Id::Album("1".to_owned())];
        let of_film = addresses.of(&film, Picture::Cover, "1");
        assert_ne!(addresses.of(&album, Picture::Cover, "1"), of_film);
        assert_ne!(addresses.of(&film, Picture::Cover, "2"), of_film);
        assert_ne!(addresses.of(&film, Picture::Scene, "1"), of_film);
        assert_eq!(addresses.of(&film, Picture::Cover, "1"), of_film);
        let number = of_film.rsplit('/').next().unwrap_or_default();
        assert_eq!(addresses.picture(number), Some(&(film, Picture::Cover)));
        assert_eq!(addresses.picture("9"), None);
        assert_eq!(addresses.picture("film"), None);
    }
}
