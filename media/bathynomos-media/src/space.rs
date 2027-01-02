//! Where the player is among the pages, and what each press asks for.

use std::collections::HashSet;

use bathynomos_audio_core::server::Trouble;
use bathynomos_controller::buttons::Button;
use bathynomos_film_core::library::sort_key;
use jiff::Timestamp;

use crate::home::Home;
use crate::page::{About, Action, Entry, Heading, Layout, Page, Section};
use crate::servers::Line;
use crate::title::{Id, Medium, Title};

/// Episodes on the page of podcasts: the others are on that of each.
const MOST_NEW: usize = 30;

/// All that the player has.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Collection {
    /// What the player goes on with.
    pub started: Vec<Title>,
    pub held: Vec<Title>,
}

/// What a title tells on its page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Told {
    /// Such as who made it and when.
    pub facts: Vec<String>,
    pub summary: String,
    /// The player is in the middle of it.
    pub is_under_way: bool,
    pub sections: Vec<Section>,
}

/// What is asked of the program.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// To tell what this title holds: its page has just opened.
    Tell(Id),
    /// To play it from the place that was left.
    Open(Box<Title>),
    /// For what the player looks for.
    Find,
    /// To have this podcast among the others.
    Follow(Id),
    Unfollow(Id),
    /// What the servers have now: their page has just opened.
    Servers,
    /// For a server to link.
    AddServer,
    /// To sign in to the server of this place among those that were found.
    Enter(usize),
    /// To sign in again to this one.
    SignIn(Box<Line>),
    /// To forget the one of this owner.
    RemoveServer(String),
    /// To leave multimedia.
    Leave,
}

/// What came of a press.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Nothing moves that way.
    Still,
    Moved,
    Asked(Ask),
}

fn actions(actions: &[Action]) -> Section {
    Section {
        heading: Heading::Actions,
        layout: Layout::Line,
        entries: actions.iter().copied().map(Entry::Action).collect(),
    }
}

/// What can be done with this title.
fn of_title(id: &Id) -> Section {
    actions(match id {
        Id::Podcast(_) => &[Action::Open, Action::Unfollow],
        Id::FoundPodcast(_) => &[Action::Follow],
        _ => &[Action::Open],
    })
}

/// What can be done with this server.
fn of_server(line: &Line) -> Section {
    let is_closed = line.trouble.is_some_and(Trouble::is_of_account);
    actions(if is_closed {
        &[Action::SignIn, Action::RemoveServer]
    } else {
        &[Action::RemoveServer]
    })
}

#[derive(Debug, Clone)]
pub struct Space {
    collection: Collection,
    home: Home,
    servers: Vec<Line>,
    /// From the home to the page that shows.
    pages: Vec<Page>,
}

/// Nothing is known yet of what the player has.
impl Default for Space {
    fn default() -> Self {
        Self {
            collection: Collection::default(),
            home: Home::default(),
            servers: Vec::new(),
            pages: vec![Page::new(About::Home, Vec::new())],
        }
    }
}

impl Space {
    pub fn new(collection: Collection, now: Timestamp) -> Self {
        let mut space = Self::default();
        space.renew(collection, now);
        space
    }

    /// From the home to the one that shows.
    pub fn pages(&self) -> &[Page] {
        &self.pages
    }

    /// The one that shows.
    pub fn page(&self) -> &Page {
        &self.pages[self.pages.len() - 1]
    }

    fn page_mut(&mut self) -> &mut Page {
        let last = self.pages.len() - 1;
        &mut self.pages[last]
    }

    /// The media that have a page.
    pub fn media(&self) -> &[Medium] {
        &self.home.media
    }

    /// Titles of a medium whose covers tell of it, the last left first.
    pub fn sample(&self, medium: Medium, most: usize) -> Vec<&Title> {
        let titles = self.home.resumed.iter().chain(&self.collection.held);
        let mut seen = HashSet::new();
        titles
            .filter(|title| title.medium == medium && seen.insert(title.page()))
            .take(most)
            .collect()
    }

    /// Changes what the player has, under every page.
    pub fn renew(&mut self, collection: Collection, now: Timestamp) {
        self.home = Home::new(&collection.started, &collection.held, now);
        self.collection = collection;
        for place in 0..self.pages.len() {
            let sections = match &self.pages[place].about {
                About::Home => self.of_home(),
                About::Medium(medium) => self.of_medium(*medium),
                _ => continue,
            };
            self.pages[place].renew(sections);
        }
    }

    /// Changes what the pages tell of the servers. That of one which is gone closes.
    pub fn renew_servers(&mut self, servers: Vec<Line>) {
        self.servers = servers;
        let sections = self.of_servers();
        let servers = &self.servers;
        self.pages.retain_mut(|page| {
            match &page.about {
                About::Servers => page.renew(sections.clone()),
                About::Server(line) => {
                    let mut servers = servers.iter();
                    let Some(now) = servers.find(|it| it.owner == line.owner) else {
                        return false;
                    };
                    page.renew(vec![of_server(now)]);
                    page.about = About::Server(Box::new(now.clone()));
                }
                _ => {}
            }
            true
        });
    }

    /// Opens the page of the servers that are at this address, by their names.
    pub fn show_address(&mut self, address: String, names: impl IntoIterator<Item = String>) {
        let found = Section {
            heading: Heading::All,
            layout: Layout::List,
            entries: names.into_iter().map(Entry::Found).collect(),
        };
        self.pages
            .push(Page::new(About::Address(address), vec![found]));
    }

    /// Goes back to the page of the servers, where there is another one now.
    pub fn show_servers(&mut self) {
        let is_shown = |page: &Page| page.about == About::Servers;
        if let Some(place) = self.pages.iter().position(is_shown) {
            self.pages.truncate(place + 1);
        }
    }

    /// Fills the pages of a title with what it holds.
    pub fn tell(&mut self, id: &Id, told: &Told) {
        for page in self.pages.iter_mut().filter(|page| page.is_of(id)) {
            page.facts.clone_from(&told.facts);
            page.summary.clone_from(&told.summary);
            page.is_under_way = told.is_under_way;
            page.renew([&[of_title(id)], &told.sections[..]].concat());
        }
    }

    /// Opens the page of what these words found.
    pub fn show_found(&mut self, words: String, found: Vec<Title>) {
        let found = Section::of_titles(Heading::All, Layout::Grid, found);
        self.pages.push(Page::new(About::Found(words), vec![found]));
    }

    /// Puts a title in place of another, which it is now: a podcast has another name once it
    /// is followed.
    pub fn rename(&mut self, id: &Id, title: &Title) {
        for page in &mut self.pages {
            if page.is_of(id) {
                page.about = About::Title(Box::new(title.clone()));
                page.renew(vec![of_title(&title.id)]);
            } else if matches!(page.about, About::Found(_)) {
                page.rename(id, title);
            }
        }
    }

    /// The grid of the page that shows has that many `columns`.
    pub fn press(&mut self, button: Button, columns: usize) -> Outcome {
        match button {
            Button::Confirm => self.confirm(),
            Button::Back if self.pages.len() > 1 => {
                self.pages.pop();
                Outcome::Moved
            }
            Button::Back => Outcome::Asked(Ask::Leave),
            Button::Previous | Button::Next => self.turn(button == Button::Next),
            _ if self.page_mut().walk(button, columns) => Outcome::Moved,
            _ => Outcome::Still,
        }
    }

    /// A finger touched an entry.
    pub fn touch(&mut self, section: usize, place: usize) -> Outcome {
        if self.page_mut().point(section, place) {
            self.confirm()
        } else {
            Outcome::Still
        }
    }

    /// Goes to the page of a medium, in place of that of another.
    pub fn go_to(&mut self, medium: Medium) {
        if matches!(self.page().about, About::Medium(_)) {
            self.pages.pop();
        }
        let sections = self.of_medium(medium);
        self.pages.push(Page::new(About::Medium(medium), sections));
    }

    fn confirm(&mut self) -> Outcome {
        let Some((heading, entry)) = self.page().focused() else {
            return Outcome::Still;
        };
        match entry.clone() {
            Entry::Medium(medium) => {
                self.go_to(medium);
                Outcome::Moved
            }
            Entry::Servers => {
                let page = Page::new(About::Servers, self.of_servers());
                self.pages.push(page);
                Outcome::Asked(Ask::Servers)
            }
            Entry::Server(line) => {
                let sections = vec![of_server(&line)];
                self.pages.push(Page::new(About::Server(line), sections));
                Outcome::Moved
            }
            Entry::Found(_) => match self.page().focus() {
                Some((_, place)) => Outcome::Asked(Ask::Enter(place)),
                None => Outcome::Still,
            },
            Entry::Action(action) => match (action, &self.page().about) {
                (Action::Find, _) => Outcome::Asked(Ask::Find),
                (Action::AddServer, _) => Outcome::Asked(Ask::AddServer),
                (Action::SignIn, About::Server(line)) => Outcome::Asked(Ask::SignIn(line.clone())),
                (Action::RemoveServer, About::Server(line)) => {
                    Outcome::Asked(Ask::RemoveServer(line.owner.clone()))
                }
                (Action::Open, About::Title(title)) => Outcome::Asked(Ask::Open(title.clone())),
                (Action::Follow, About::Title(title)) => {
                    Outcome::Asked(Ask::Follow(title.id.clone()))
                }
                (Action::Unfollow, About::Title(title)) => {
                    Outcome::Asked(Ask::Unfollow(title.id.clone()))
                }
                _ => Outcome::Still,
            },
            Entry::Title(title) if heading.plays() || title.part_of.is_some() => {
                Outcome::Asked(Ask::Open(title))
            }
            Entry::Title(title) => self.show_title(title),
        }
    }

    /// Opens the page of a title.
    pub fn show_title(&mut self, title: Box<Title>) -> Outcome {
        let id = title.id.clone();
        self.pages
            .push(Page::new(About::Title(title), vec![of_title(&id)]));
        Outcome::Asked(Ask::Tell(id))
    }

    /// Goes from the page of a medium to the one beside it.
    fn turn(&mut self, is_next: bool) -> Outcome {
        let About::Medium(medium) = self.page().about else {
            return Outcome::Still;
        };
        let mut media = self.home.media.iter();
        let beside = if is_next {
            media.find(|it| **it > medium)
        } else {
            media.rfind(|it| **it < medium)
        };
        match beside.copied() {
            Some(medium) => {
                self.go_to(medium);
                Outcome::Moved
            }
            None => Outcome::Still,
        }
    }

    fn of_home(&self) -> Vec<Section> {
        let Home {
            resumed,
            new,
            media,
        } = &self.home;
        vec![
            Section::of_titles(Heading::Resumed, Layout::Line, resumed.clone()),
            Section::of_titles(Heading::New, Layout::Line, new.clone()),
            Section {
                heading: Heading::Media,
                layout: Layout::Grid,
                entries: media
                    .iter()
                    .copied()
                    .map(Entry::Medium)
                    .chain([Entry::Servers])
                    .collect(),
            },
        ]
    }

    fn of_servers(&self) -> Vec<Section> {
        let lines = self.servers.iter().cloned();
        vec![
            actions(&[Action::AddServer]),
            Section {
                heading: Heading::All,
                layout: Layout::List,
                entries: lines.map(Box::new).map(Entry::Server).collect(),
            },
        ]
    }

    fn of_medium(&self, medium: Medium) -> Vec<Section> {
        let started = Home::new(&self.collection.started, &[], Timestamp::UNIX_EPOCH).resumed;
        let of_medium = started.into_iter().filter(|title| title.medium == medium);
        let (next, resumed): (Vec<_>, Vec<_>) =
            of_medium.partition(|title| title.reached.is_some_and(|reached| reached.share == 0.0));
        let held = self.collection.held.iter();
        let (mut new, mut all): (Vec<_>, Vec<_>) = held
            .filter(|title| title.medium == medium)
            .cloned()
            .partition(|title| matches!(title.id, Id::PodcastEpisode(_)));
        new.sort_by_key(|title| std::cmp::Reverse(title.added));
        new.truncate(MOST_NEW);
        all.sort_by_cached_key(|title| sort_key(&title.name));
        let finds: &[Action] = match medium {
            Medium::Podcasts => &[Action::Find],
            _ => &[],
        };
        vec![
            actions(finds),
            Section::of_titles(Heading::Resumed, Layout::Line, resumed),
            Section::of_titles(Heading::Next, Layout::Line, next),
            Section::of_titles(Heading::New, Layout::List, new),
            Section::of_titles(Heading::All, Layout::Grid, all),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::title::{Pictures, Reached};

    fn title(medium: Medium, name: &str) -> Title {
        Title {
            id: Id::Film(name.to_owned()),
            part_of: None,
            medium,
            name: name.to_owned(),
            number: None,
            by: String::new(),
            length: None,
            added: None,
            reached: None,
            pictures: Pictures::default(),
        }
    }

    fn left(medium: Medium, name: &str, share: f64) -> Title {
        Title {
            reached: Some(Reached { share, at: None }),
            ..title(medium, name)
        }
    }

    fn collection() -> Collection {
        let episode = Title {
            id: Id::PodcastEpisode("episode".to_owned()),
            part_of: Some(Id::Podcast("waves".to_owned())),
            ..title(Medium::Podcasts, "Episode")
        };
        Collection {
            started: vec![
                left(Medium::Books, "Volume 4", 0.0),
                left(Medium::Books, "Volume 2", 0.5),
            ],
            held: vec![
                title(Medium::Books, "Zig"),
                title(Medium::Books, "Alix"),
                title(Medium::Podcasts, "Waves"),
                episode,
            ],
        }
    }

    fn space() -> Space {
        Space::new(collection(), Timestamp::UNIX_EPOCH)
    }

    fn shown(space: &Space) -> Vec<(Heading, Vec<&str>)> {
        let sections = space.page().sections().iter();
        sections
            .map(|section| {
                let titles = section.entries.iter().filter_map(Entry::title);
                (section.heading, titles.map(|it| &it.name[..]).collect())
            })
            .collect()
    }

    fn id(name: &str) -> Id {
        Id::Film(name.to_owned())
    }

    #[test]
    fn a_medium_tells_what_goes_on_then_what_follows_then_all_of_it() {
        let mut space = space();
        space.go_to(Medium::Books);
        let expected = [
            (Heading::Resumed, vec!["Volume 2"]),
            (Heading::Next, vec!["Volume 4"]),
            (Heading::All, vec!["Alix", "Zig"]),
        ];
        assert_eq!(shown(&space), expected);
        assert_eq!(space.press(Button::Previous, 4), Outcome::Moved);
        let expected = [
            (Heading::Actions, vec![]),
            (Heading::New, vec!["Episode"]),
            (Heading::All, vec!["Waves"]),
        ];
        assert_eq!(shown(&space), expected);
        let focused = space.page().focused().map(|(heading, _)| heading);
        assert_eq!(focused, Some(Heading::New));
        assert_eq!(space.press(Button::Previous, 4), Outcome::Still);
        space.press(Button::Back, 4);
        assert_eq!(space.page().about, About::Home);
    }

    #[test]
    fn what_goes_on_plays_at_once_and_the_rest_has_a_page() {
        let mut space = space();
        let played = space.press(Button::Confirm, 2);
        assert_eq!(
            played,
            Outcome::Asked(Ask::Open(Box::new(left(Medium::Books, "Volume 4", 0.0))))
        );
        // The last medium, which is that of the books.
        space.press(Button::Down, 2);
        space.press(Button::Right, 2);
        assert_eq!(space.press(Button::Confirm, 2), Outcome::Moved);
        assert_eq!(space.page().about, About::Medium(Medium::Books));
        let opened = space.touch(2, 1);
        assert_eq!(opened, Outcome::Asked(Ask::Tell(id("Zig"))));
        let act = space.press(Button::Confirm, 2);
        assert_eq!(
            act,
            Outcome::Asked(Ask::Open(Box::new(title(Medium::Books, "Zig"))))
        );
        space.press(Button::Back, 2);
        space.press(Button::Back, 2);
        assert_eq!(space.press(Button::Back, 2), Outcome::Asked(Ask::Leave));
    }

    #[test]
    fn a_part_plays_from_the_page_of_its_title() {
        let mut space = space();
        space.go_to(Medium::Books);
        space.touch(2, 0);
        let part = title(Medium::Books, "Volume 1");
        let parts = Section::of_titles(Heading::Parts, Layout::Line, [part.clone()]);
        let told = Told {
            sections: vec![parts],
            ..Told::default()
        };
        space.tell(&id("Alix"), &told);
        assert_eq!(space.touch(1, 0), Outcome::Asked(Ask::Open(Box::new(part))));
        assert_eq!(space.touch(1, 1), Outcome::Still);
    }

    #[test]
    fn a_podcast_that_is_found_is_the_same_page_once_it_is_followed() {
        let mut space = Space::new(Collection::default(), Timestamp::UNIX_EPOCH);
        space.go_to(Medium::Podcasts);
        assert_eq!(space.press(Button::Confirm, 2), Outcome::Asked(Ask::Find));
        let podcast = |id| Title {
            id,
            ..title(Medium::Podcasts, "Waves")
        };
        let found = Id::FoundPodcast("https://sea.example/waves".to_owned());
        let followed = Id::Podcast("waves".to_owned());
        space.show_found("waves".to_owned(), vec![podcast(found.clone())]);
        assert_eq!(
            space.press(Button::Confirm, 2),
            Outcome::Asked(Ask::Tell(found.clone()))
        );
        let follow = space.press(Button::Confirm, 2);
        assert_eq!(follow, Outcome::Asked(Ask::Follow(found.clone())));
        space.rename(&found, &podcast(followed.clone()));
        space.press(Button::Right, 2);
        let unfollow = space.press(Button::Confirm, 2);
        assert_eq!(unfollow, Outcome::Asked(Ask::Unfollow(followed.clone())));
        space.press(Button::Back, 2);
        assert_eq!(
            space.press(Button::Confirm, 2),
            Outcome::Asked(Ask::Tell(followed))
        );
    }

    #[test]
    fn a_server_is_added_then_removed() {
        let mut space = space();
        // After the last medium.
        for button in [Button::Down, Button::Right, Button::Right] {
            space.press(button, 3);
        }
        let servers = space.press(Button::Confirm, 3);
        assert_eq!(servers, Outcome::Asked(Ask::Servers));
        assert_eq!(space.page().about, About::Servers);
        let add = space.press(Button::Confirm, 3);
        assert_eq!(add, Outcome::Asked(Ask::AddServer));
        let names = ["Jellyfin", "Komga"].map(str::to_owned);
        space.show_address("nas".to_owned(), names);
        space.press(Button::Down, 3);
        let enter = space.press(Button::Confirm, 3);
        assert_eq!(enter, Outcome::Asked(Ask::Enter(1)));

        let mut komga = Line {
            owner: "ada".to_owned(),
            kind: "Komga".to_owned(),
            name: "Komga".to_owned(),
            address: "http://nas:25600".to_owned(),
            person: "Ada".to_owned(),
            trouble: None,
        };
        space.show_servers();
        space.renew_servers(vec![komga.clone()]);
        space.touch(1, 0);
        let remove = Outcome::Asked(Ask::RemoveServer("ada".to_owned()));
        assert_eq!(space.press(Button::Confirm, 3), remove);
        komga.trouble = Some(Trouble::Refused);
        space.renew_servers(vec![komga.clone()]);
        let sign_in = space.touch(0, 0);
        assert_eq!(sign_in, Outcome::Asked(Ask::SignIn(Box::new(komga))));
        space.renew_servers(Vec::new());
        assert_eq!(space.page().about, About::Servers);
        assert_eq!(space.press(Button::Confirm, 3), add);
    }

    #[test]
    fn what_changes_under_the_pages_leaves_the_player_there() {
        let mut space = space();
        space.go_to(Medium::Books);
        space.press(Button::Down, 2);
        space.press(Button::Down, 2);
        let mut collection = collection();
        collection.started.clear();
        collection.held.push(title(Medium::Books, "Aaron"));
        space.renew(collection, Timestamp::UNIX_EPOCH);
        assert_eq!(
            shown(&space),
            [(Heading::All, vec!["Aaron", "Alix", "Zig"])]
        );
        let focused = space.page().focused().and_then(|(_, it)| it.title());
        assert_eq!(focused.map(|title| &title.name[..]), Some("Alix"));
    }

    #[test]
    fn the_focus_follows_a_title_that_is_begun() {
        let now = Timestamp::UNIX_EPOCH;
        let new = |name| Title {
            added: Some(now),
            ..title(Medium::Books, name)
        };
        let held = vec![new("Alix"), new("Zig")];
        let collection = |started| Collection {
            started,
            held: held.clone(),
        };
        let mut space = Space::new(collection(Vec::new()), now);
        let focused = |space: &Space| {
            let (heading, entry) = space.page().focused()?;
            Some((heading, entry.title()?.name.clone()))
        };
        assert!(space.page_mut().point(0, 1));
        let before = focused(&space);
        assert_eq!(before.as_ref().map(|it| it.0), Some(Heading::New));
        let name = before.map(|it| it.1).unwrap_or_default();
        space.renew(collection(vec![left(Medium::Books, &name, 0.5)]), now);
        assert_eq!(focused(&space), Some((Heading::Resumed, name)));
    }
}
