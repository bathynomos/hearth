//! A page: sections of entries, one under the other, and where the focus is among them.

use std::sync::Arc;

use bathynomos_controller::buttons::Button;
use bathynomos_kit::grid::{self, Step};

use crate::servers::Line;
use crate::title::{Id, Medium, Title};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heading {
    /// What one can do with the title of the page.
    Actions,
    /// Under way.
    Resumed,
    /// What follows something that is finished.
    Next,
    New,
    /// The way to the page of each medium.
    Media,
    /// All that a medium holds.
    All,
    /// What a title is made of.
    Parts,
    /// The episodes of one; `None` for those that are apart from the seasons.
    Season(Option<u32>),
}

impl Heading {
    /// Whether its titles play at once, where the others open their page.
    pub fn plays(self) -> bool {
        matches!(
            self,
            Self::Resumed | Self::Next | Self::Parts | Self::Season(_)
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// Side by side on one line, which keeps its entry.
    Line,
    /// One under the other.
    List,
    /// On as many lines as it takes.
    Grid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Play, read or listen, from the place that was left.
    Open,
    /// Look for a podcast, to follow it.
    Find,
    Follow,
    Unfollow,
    /// Look for a server, to link it.
    AddServer,
    /// Enter a server again, which does not let the player in any more.
    SignIn,
    RemoveServer,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Title(Box<Title>),
    Medium(Medium),
    Action(Action),
    /// The way to the page of the servers.
    Servers,
    Server(Box<Line>),
    /// A server that was just found, by its name.
    Found(String),
}

impl Entry {
    /// Whether it is about the same, whatever is told of it now.
    fn is_like(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Title(one), Self::Title(other)) => one.id == other.id,
            (Self::Server(one), Self::Server(other)) => one.owner == other.owner,
            _ => self == other,
        }
    }

    pub fn title(&self) -> Option<&Title> {
        match self {
            Self::Title(title) => Some(title),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub heading: Heading,
    pub layout: Layout,
    pub entries: Vec<Entry>,
}

impl Section {
    pub fn of_titles(
        heading: Heading,
        layout: Layout,
        titles: impl IntoIterator<Item = Title>,
    ) -> Self {
        Self {
            heading,
            layout,
            entries: titles.into_iter().map(Box::new).map(Entry::Title).collect(),
        }
    }

    /// Of how many entries a line is.
    fn columns(&self, of_grid: usize) -> usize {
        match self.layout {
            Layout::Line => self.entries.len(),
            Layout::List => 1,
            Layout::Grid => of_grid,
        }
        .max(1)
    }
}

/// What a page is about.
#[derive(Debug, Clone, PartialEq)]
pub enum About {
    Home,
    Medium(Medium),
    /// What these words found.
    Found(String),
    Title(Box<Title>),
    /// Those that are linked.
    Servers,
    Server(Box<Line>),
    /// The servers that are at an address, where there are several.
    Address(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub about: About,
    /// Of a title, once they are told.
    pub facts: Vec<String>,
    pub summary: String,
    pub is_under_way: bool,
    /// None is empty. Another one each time that they change.
    sections: Arc<[Section]>,
    section: usize,
    /// The entry of each section that has the focus, or gets it back.
    places: Vec<usize>,
    /// The player gave the focus to an entry.
    is_chosen: bool,
}

impl Page {
    pub fn new(about: About, sections: Vec<Section>) -> Self {
        let mut page = Self {
            about,
            facts: Vec::new(),
            summary: String::new(),
            is_under_way: false,
            sections: Arc::default(),
            section: 0,
            places: Vec::new(),
            is_chosen: false,
        };
        page.renew(sections);
        page
    }

    pub fn sections(&self) -> &Arc<[Section]> {
        &self.sections
    }

    /// The section that has the focus, and the place of its entry.
    pub fn focus(&self) -> Option<(usize, usize)> {
        Some((self.section, *self.places.get(self.section)?))
    }

    pub fn focused(&self) -> Option<(Heading, &Entry)> {
        let (section, place) = self.focus()?;
        let section = self.sections.get(section)?;
        Some((section.heading, section.entries.get(place)?))
    }

    pub fn is_of(&self, id: &Id) -> bool {
        matches!(&self.about, About::Title(title) if title.id == *id)
    }

    /// The section that has the focus at first: what can be done comes before the titles
    /// only on the page of one.
    fn start(&self) -> usize {
        if matches!(self.about, About::Title(_) | About::Server(_)) {
            return 0;
        }
        let mut sections = self.sections.iter();
        let titles = sections.position(|section| section.heading != Heading::Actions);
        titles.unwrap_or(0)
    }

    /// Changes what it shows. Once the player chose an entry, the focus stays there, follows
    /// it to another section, or goes to what took its place.
    pub fn renew(&mut self, sections: Vec<Section>) {
        let sections: Vec<_> = sections
            .into_iter()
            .filter(|section| !section.entries.is_empty())
            .collect();
        let before = |section: &Section| {
            let is_same = |old: &Section| old.heading == section.heading;
            self.sections.iter().position(is_same)
        };
        let places = sections
            .iter()
            .map(|section| {
                let Some(before) = before(section) else {
                    return 0;
                };
                let place = self.places[before];
                let entry = &self.sections[before].entries[place];
                let now = section.entries.iter().position(|it| it.is_like(entry));
                now.unwrap_or(place).min(section.entries.len() - 1)
            })
            .collect();
        let section = sections
            .iter()
            .position(|section| before(section) == Some(self.section))
            .unwrap_or_else(|| self.section.min(sections.len().saturating_sub(1)));
        let focused = self.focused().map(|(_, entry)| entry.clone());
        (self.sections, self.section, self.places) = (sections.into(), section, places);
        if !self.is_chosen {
            self.section = self.start();
            self.places.fill(0);
            return;
        }
        let Some(entry) = focused else {
            return;
        };
        let is_kept = self.focused().is_some_and(|(_, now)| now.is_like(&entry));
        let mut sections = self.sections.iter().enumerate();
        let moved = sections.find_map(|(section, it)| {
            let place = it.entries.iter().position(|it| it.is_like(&entry))?;
            Some((section, place))
        });
        if let Some((section, place)) = moved.filter(|_| !is_kept) {
            self.point(section, place);
        }
    }

    /// Puts a title in place of another, where it is.
    pub fn rename(&mut self, id: &Id, title: &Title) {
        let mut sections = self.sections.to_vec();
        let entries = sections.iter_mut().flat_map(|section| &mut section.entries);
        for entry in entries {
            if entry.title().is_some_and(|it| it.id == *id) {
                *entry = Entry::Title(Box::new(title.clone()));
            }
        }
        self.sections = sections.into();
    }

    /// Gives the focus to an entry. False when it is not there.
    pub fn point(&mut self, section: usize, place: usize) -> bool {
        let of = self.sections.get(section);
        let is_there = of.is_some_and(|section| place < section.entries.len());
        if is_there {
            self.section = section;
            self.places[section] = place;
            self.is_chosen = true;
        }
        is_there
    }

    /// Moves the focus, and tells whether it did. A grid has that many `columns`.
    pub fn walk(&mut self, button: Button, columns: usize) -> bool {
        let Some((at, place)) = self.focus() else {
            return false;
        };
        let (step, next) = match button {
            Button::Up => (Step::Up, at.checked_sub(1)),
            Button::Down => (Step::Down, Some(at + 1)),
            Button::Left => (Step::Left, None),
            Button::Right => (Step::Right, None),
            _ => return false,
        };
        let section = &self.sections[at];
        let count = section.entries.len();
        if let Some(place) = grid::walk(place, count, section.columns(columns), step) {
            return self.point(at, place);
        }
        let Some((next, section)) = next.and_then(|at| Some((at, self.sections.get(at)?))) else {
            return false;
        };
        let last = section.entries.len() - 1;
        let place = match (section.layout, button) {
            (Layout::Line, _) => self.places[next],
            // By the side it is entered from.
            (_, Button::Up) => last - last % section.columns(columns),
            _ => 0,
        };
        self.point(next, place)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::title::Pictures;

    fn titles(heading: Heading, layout: Layout, names: &str) -> Section {
        let titles = names.chars().map(|name| Title {
            id: Id::Film(name.to_string()),
            part_of: None,
            medium: Medium::Films,
            name: name.to_string(),
            number: None,
            by: String::new(),
            length: None,
            added: None,
            reached: None,
            pictures: Pictures::default(),
        });
        Section::of_titles(heading, layout, titles)
    }

    fn page() -> Page {
        let sections = vec![
            titles(Heading::Resumed, Layout::Line, "abc"),
            titles(Heading::New, Layout::List, ""),
            titles(Heading::Parts, Layout::List, "de"),
            titles(Heading::All, Layout::Grid, "fghijkl"),
        ];
        Page::new(About::Home, sections)
    }

    fn name(page: &Page) -> &str {
        let entry = page.focused().and_then(|(_, entry)| entry.title());
        entry.map_or("", |title| &title.name)
    }

    fn walk(page: &mut Page, buttons: &[Button]) -> String {
        let steps = buttons.iter().map(|button| {
            page.walk(*button, 3);
            name(page).to_owned()
        });
        steps.collect()
    }

    #[test]
    fn the_focus_goes_through_every_section() {
        use Button::{Down, Left, Right, Up};
        let mut page = page();
        assert_eq!(page.sections().len(), 3, "an empty section is not shown");
        assert_eq!(walk(&mut page, &[Right, Right, Right]), "bcc");
        assert_eq!(walk(&mut page, &[Down, Right, Down, Down]), "ddef");
        assert_eq!(walk(&mut page, &[Right, Right, Right, Down, Down]), "ghhkl");
        assert_eq!(walk(&mut page, &[Down, Up, Left, Up]), "liif");
        assert_eq!(walk(&mut page, &[Up, Up, Up]), "edc");
    }

    #[test]
    fn the_focus_is_on_what_comes_first_until_the_player_moves_it() {
        let mut page = Page::new(About::Home, vec![titles(Heading::All, Layout::Grid, "ab")]);
        let sections = || {
            vec![
                Section {
                    heading: Heading::Actions,
                    layout: Layout::Line,
                    entries: vec![Entry::Action(Action::Find)],
                },
                titles(Heading::New, Layout::Line, "n"),
                titles(Heading::All, Layout::Grid, "ab"),
            ]
        };
        page.renew(sections());
        assert_eq!(name(&page), "n");
        page.walk(Button::Down, 2);
        page.renew(sections()[1..].to_vec());
        assert_eq!(name(&page), "a");
    }

    #[test]
    fn a_finger_points_only_at_what_is_there() {
        let mut page = page();
        assert!(page.point(2, 6) && !page.point(2, 7) && !page.point(3, 0));
        assert_eq!(name(&page), "l");
    }

    #[test]
    fn the_focus_stays_on_its_entry_when_the_page_changes() {
        let mut page = page();
        page.point(2, 2);
        let all = titles(Heading::All, Layout::Grid, "xyh");
        page.renew(vec![titles(Heading::New, Layout::Line, "n"), all]);
        assert_eq!(name(&page), "h");
        page.renew(vec![titles(Heading::All, Layout::Grid, "xy")]);
        assert_eq!(
            name(&page),
            "y",
            "the last one, where nothing took its place"
        );
        page.renew(vec![titles(Heading::New, Layout::Line, "n")]);
        assert_eq!(name(&page), "n");
        page.renew(Vec::new());
        assert!(page.focused().is_none() && !page.walk(Button::Down, 3));
    }
}
