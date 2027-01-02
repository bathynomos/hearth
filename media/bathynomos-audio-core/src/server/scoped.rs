//! A server among several: what it names is told apart from what the others do.

use bathynomos_kit::copying::Part;

use super::{Moment, Playlist, Result, Row, Server, Stop};
use crate::book::Mark;
use crate::library::{Clue, Song};
use crate::lyrics::Lyrics;

/// Outside, each name of the server starts with its scope.
pub struct Scoped<S> {
    server: S,
    scope: String,
}

/// The scope of a name, which is that of its server.
pub fn scope_of(name: &str) -> Option<&str> {
    Some(name.split_once('/')?.0)
}

/// What this name of a server is called outside.
pub fn outside(scope: &str, name: &str) -> String {
    format!("{scope}/{name}")
}

impl<S: Server> Scoped<S> {
    /// The scope has no `/`.
    pub fn new(server: S, scope: String) -> Self {
        Self { server, scope }
    }

    fn outside(&self, name: &str) -> String {
        outside(&self.scope, name)
    }

    fn inside<'a>(&self, name: &'a str) -> &'a str {
        let name_in = name
            .strip_prefix(&*self.scope)
            .and_then(|it| it.strip_prefix('/'));
        debug_assert!(name_in.is_some(), "it is of another server");
        name_in.unwrap_or(name)
    }

    fn all_outside(&self, songs: Vec<Song>) -> Vec<Song> {
        let songs = songs.into_iter().map(|song| Song {
            id: self.outside(&song.id),
            cover: song.cover.as_deref().map(|cover| self.outside(cover)),
            // Empty, it tells that the server does not know.
            shelf: if song.shelf.is_empty() {
                String::new()
            } else {
                self.outside(&song.shelf)
            },
            ..song
        });
        songs.collect()
    }
}

impl<S: Server> Server for Scoped<S> {
    fn songs(&self) -> Result<Vec<Song>> {
        Ok(self.all_outside(self.server.songs()?))
    }

    fn row(&self, row: Row) -> Result<Vec<Clue>> {
        let clues = self.server.row(row)?.into_iter().map(|clue| match clue {
            Clue::Song(song) => Clue::Song(self.outside(&song)),
            Clue::Shelf(shelf) => Clue::Shelf(self.outside(&shelf)),
        });
        Ok(clues.collect())
    }

    fn playlists(&self) -> Result<Vec<Playlist>> {
        let playlists = self.server.playlists()?.into_iter();
        let playlists = playlists.map(|playlist| Playlist {
            id: self.outside(&playlist.id),
            ..playlist
        });
        Ok(playlists.collect())
    }

    fn playlist(&self, id: &str) -> Result<Vec<Song>> {
        Ok(self.all_outside(self.server.playlist(self.inside(id))?))
    }

    fn list(&self) -> Result<Vec<Song>> {
        Ok(self.all_outside(self.server.list()?))
    }

    fn put_in_list(&self, song: &str, is_in: bool) -> Result<()> {
        self.server.put_in_list(self.inside(song), is_in)
    }

    fn lyrics(&self, song: &str) -> Result<Option<Lyrics>> {
        self.server.lyrics(self.inside(song))
    }

    fn cover(&self, name: &str, width: u32) -> Result<Option<Vec<u8>>> {
        self.server.cover(self.inside(name), width)
    }

    fn tell_of(&self, song: &str, moment: Moment) -> Result<()> {
        self.server.tell_of(self.inside(song), moment)
    }

    fn stops(&self) -> Result<Vec<Stop>> {
        let stops = self.server.stops()?.into_iter().map(|stop| Stop {
            shelf: self.outside(&stop.shelf),
            ..stop
        });
        Ok(stops.collect())
    }

    fn stop_of(&self, shelf: &str) -> Result<Option<Stop>> {
        let stop = self.server.stop_of(self.inside(shelf))?;
        Ok(stop.map(|stop| Stop {
            shelf: self.outside(&stop.shelf),
            ..stop
        }))
    }

    fn stop_at(&self, stop: &Stop) -> Result<()> {
        self.server.stop_at(&Stop {
            shelf: self.inside(&stop.shelf).to_owned(),
            ..stop.clone()
        })
    }

    fn marks(&self, song: &str) -> Result<Option<Vec<Mark>>> {
        self.server.marks(self.inside(song))
    }

    fn address_of(&self, song: &str) -> Option<String> {
        self.server.address_of(self.inside(song))
    }

    fn part(&self, song: &str, start: u64, length: u64, version: Option<&str>) -> Result<Part> {
        let song = self.inside(song);
        self.server.part(song, start, length, version)
    }
}

#[cfg(test)]
mod tests {
    use super::super::subsonic;
    use super::*;

    #[test]
    fn a_name_goes_out_and_comes_back() {
        let server = subsonic::Account::new("http://nowhere", "Ada", "secret");
        let server = Scoped::new(
            subsonic::Server::new(server, bathynomos_kit::http::agent()),
            "ada".to_owned(),
        );
        let name = server.outside("al/42");
        assert_eq!(name, "ada/al/42");
        assert_eq!(scope_of(&name), Some("ada"));
        assert_eq!(server.inside(&name), "al/42");
        assert_eq!(scope_of("42"), None);
    }
}
