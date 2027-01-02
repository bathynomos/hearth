//! Looks for podcasts, and follows them.

use std::io;
use std::pin::Pin;
use std::sync::Arc;

use bathynomos_audio_core::server::Trouble;
use bathynomos_kit::worker::Worker;
use bathynomos_media::title::{Id, Title};
use bathynomos_media::{Answer, NotFollowed, Podcasts};
use cxx_qt::{CxxQtType, Threading};
use tracing::warn;

use crate::bridge::{MediaSpace, ffi};
use crate::typing::wait;

pub struct Search {
    podcasts: Arc<Podcasts>,
    /// Reads and keeps the podcasts of this device, which never waits for a server.
    worker: Worker,
}

impl MediaSpace {
    /// Has the podcasts of the directories, and those that are followed, come to the pages.
    pub(crate) fn open_search(mut self: Pin<&mut Self>, podcasts: Arc<Podcasts>) -> io::Result<()> {
        self.as_mut().rust_mut().search = Some(Search {
            podcasts,
            worker: Worker::new("search")?,
        });
        Ok(())
    }

    pub(crate) fn find_podcast(mut self: Pin<&mut Self>, words: String) {
        let there = self.qt_thread();
        let Some(podcasts) = self.search.as_ref().map(|it| Arc::clone(&it.podcasts)) else {
            return;
        };
        let number = self.as_mut().await_answer();
        let is_asked = wait(move || {
            let found = podcasts.find(&words);
            // The window may have closed, here and below.
            let _ = there.queue(move |space| space.learn_found(number, words, found));
        });
        if !is_asked && self.as_mut().is_awaited(number) {
            self.tell_trouble(Trouble::Failed);
        }
    }

    fn learn_found(
        mut self: Pin<&mut Self>,
        number: u64,
        words: String,
        found: Result<Answer, Trouble>,
    ) {
        if !self.as_mut().is_awaited(number) {
            return;
        }
        let mut state = self.as_mut().rust_mut();
        match found {
            Ok(Answer::At(title)) => {
                let outcome = state.space.show_title(title);
                self.as_mut().follow(outcome);
            }
            Ok(Answer::Named(found)) if !found.is_empty() => {
                if let Some(search) = &state.search {
                    search.podcasts.show(&found);
                }
                state.space.show_found(words, found);
            }
            Ok(Answer::Named(_)) => return self.tell_trouble(Trouble::NoServer),
            Err(trouble) => return self.tell_trouble(trouble),
        }
        self.show_typing();
    }

    /// Has the feed tell of its podcast.
    pub(crate) fn look_at_podcast(self: Pin<&mut Self>, address: String) {
        let there = self.qt_thread();
        let Some(search) = &self.search else {
            return;
        };
        let podcasts = Arc::clone(&search.podcasts);
        // The page tells less until then.
        let _ = wait(move || match podcasts.look_at(&address) {
            Ok(told) => {
                let _ = there.queue(move |mut space| {
                    let id = Id::FoundPodcast(address);
                    space.as_mut().rust_mut().space.tell(&id, &told);
                    space.show();
                });
            }
            Err(trouble) => warn!(?trouble, "a podcast that was found is not read"),
        });
    }

    pub(crate) fn follow_podcast(mut self: Pin<&mut Self>, id: Id) {
        let there = self.qt_thread();
        let (Some(search), Id::FoundPodcast(address)) = (&self.search, &id) else {
            return;
        };
        if self.following {
            return;
        }
        let (podcasts, address) = (Arc::clone(&search.podcasts), address.clone());
        let is_asked = wait(move || {
            let followed = podcasts.follow(&address);
            let _ = there.queue(move |mut space| {
                space.as_mut().set_following(false);
                match followed {
                    Ok(title) => space.rename(&id, &title),
                    Err(NotFollowed::Absent) => space.set_trouble(ffi::Trouble::NotFollowed),
                    Err(NotFollowed::NotKept) => space.set_trouble(ffi::Trouble::NotKept),
                }
            });
        });
        self.as_mut().set_following(is_asked);
        if !is_asked {
            self.set_trouble(ffi::Trouble::NotFollowed);
        }
    }

    pub(crate) fn unfollow_podcast(self: Pin<&mut Self>, id: Id) {
        let there = self.qt_thread();
        let (Some(search), Id::Podcast(shelf)) = (&self.search, id.clone()) else {
            return;
        };
        let podcasts = Arc::clone(&search.podcasts);
        search.worker.run(move || {
            let left = podcasts.unfollow(&shelf);
            let _ = there.queue(move |mut space| match left {
                Ok(Some(title)) => {
                    space.as_mut().close_podcast(&shelf);
                    space.rename(&id, &title);
                }
                Ok(None) => space.read_again(),
                Err(error) => {
                    warn!(%error, "a podcast is still followed");
                    space.set_trouble(ffi::Trouble::NotKept);
                }
            });
        });
    }

    /// Plays a podcast, or one of its episodes. Tells whether it is one; what already plays
    /// is left to [`listen`](Self::listen).
    pub(crate) fn hear_podcast(self: Pin<&mut Self>, title: &Title) -> bool {
        let there = self.qt_thread();
        let is_one = matches!(title.page(), Id::Podcast(_)) && !self.is_heard(title);
        let Some(search) = self.search.as_ref().filter(|_| is_one) else {
            return false;
        };
        let (podcasts, title) = (Arc::clone(&search.podcasts), title.clone());
        search.worker.run(move || {
            let heard = podcasts.heard(&title);
            let _ = there.queue(move |space| match heard {
                Some(heard) => space.hear(heard),
                None => space.read_again(),
            });
        });
        true
    }

    /// Puts a title in place of another on every page.
    fn rename(mut self: Pin<&mut Self>, id: &Id, title: &Title) {
        let mut state = self.as_mut().rust_mut();
        state.space.rename(id, title);
        let is_seen = state.space.page().is_of(&title.id);
        if is_seen {
            // What was looked for is there.
            state.typing = None;
        }
        self.as_mut().show_typing();
        if let Id::FoundPodcast(address) = &title.id {
            self.as_mut().look_at_podcast(address.clone());
        }
        self.read_again();
    }
}
