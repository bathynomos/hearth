//! Everything that a player reads, hears and watches, as one collection: each medium
//! tells its titles in the same words, and the pages that show them know no other.

mod bookmarks;
mod books;
mod films;
pub mod home;
mod listening;
pub mod page;
mod places;
mod podcasts;
mod reader;
mod reading;
pub mod screening;
pub mod servers;
mod songs;
pub mod source;
pub mod space;
pub mod title;
mod watching;

pub use bookmarks::Bookmarks;
pub use books::Books;
pub use films::{Films, Video};
pub use podcasts::{Answer, NotFollowed, Podcasts};
pub use reader::FilmReader;
pub use servers::Servers;
pub use songs::{Heard, Songs};
