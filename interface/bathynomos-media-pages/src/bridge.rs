//! The `MediaSpace` QObject, implemented in `crate::space`: its declarations to C++ are
//! unsafe code.

#![allow(unsafe_code)]

use crate::space::MediaSpaceRust;

#[cxx_qt::bridge]
pub mod ffi {
    // SAFETY: types from cxx-qt-lib, declared with the headers that define them.
    unsafe extern "C++" {
        include!("cxx-qt-lib/qlist.h");
        type QList_QVariant = cxx_qt_lib::QList<cxx_qt_lib::QVariant>;
        include!("cxx-qt-lib/qmap.h");
        type QMap_QString_QVariant = cxx_qt_lib::QMap<cxx_qt_lib::QMapPair_QString_QVariant>;
        include!("cxx-qt-lib/qpoint.h");
        type QPoint = cxx_qt_lib::QPoint;
        include!("cxx-qt-lib/qurl.h");
        type QUrl = cxx_qt_lib::QUrl;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    // SAFETY: a type of the text entry bridge, declared with its header.
    #[namespace = "Qt"]
    unsafe extern "C++" {
        include!("bathynomos-design/src/text_entry_bridge.cxxqt.h");
        type Key = bathynomos_design::text_entry::HardwareKey;
    }

    // SAFETY: the QObject of the text entry bridge, declared with its header.
    #[namespace = "bathynomos"]
    unsafe extern "C++" {
        include!("bathynomos-design/src/text_entry_bridge.cxxqt.h");
        type TextEntryView = bathynomos_design::text_entry::TextEntryView;
    }

    // SAFETY: an enum of the same header. cxx-qt puts those of a QObject in no
    // namespace.
    unsafe extern "C++" {
        include!("bathynomos-design/src/text_entry_bridge.cxxqt.h");
        type TouchPhase = bathynomos_design::text_entry::TouchPhase;
    }

    // SAFETY: cxx-qt-lib's helper constructs the object with its default constructor.
    #[namespace = "rust::cxxqtlib1"]
    unsafe extern "C++" {
        include!("cxx-qt-lib/common.h");
        #[rust_name = "new_media_space"]
        fn make_unique() -> UniquePtr<MediaSpace>;
    }

    // The enums are reached in QML as `MediaSpace.<value>`; value names are unique
    // across them.

    /// The page that shows.
    #[qenum(MediaSpace)]
    enum Shown {
        HomeShows,
        MediumShows,
        TitleShows,
        BookShows,
        SoundShows,
        FilmShows,
        SearchShows,
        /// The podcasts that were found, or the servers.
        ListShows,
    }

    /// What a list that is no medium holds.
    #[qenum(MediaSpace)]
    enum Listing {
        FoundPodcasts,
        LinkedServers,
        /// Those that are at one address.
        FoundServers,
    }

    /// What the words that are typed are for.
    #[qenum(MediaSpace)]
    enum Purpose {
        ForPodcast,
        ForAddress,
        /// Who the player is on a server.
        ForName,
        /// The same, where it is an email address.
        ForMail,
        ForPassword,
    }

    #[qenum(MediaSpace)]
    enum Medium {
        Films,
        Series,
        Music,
        Podcasts,
        Books,
    }

    /// What a section is about.
    #[qenum(MediaSpace)]
    enum Heading {
        Actions,
        Resumed,
        Next,
        New,
        Media,
        All,
        Parts,
        Season,
    }

    /// What can be done with a title.
    #[qenum(MediaSpace)]
    enum Action {
        Open,
        Find,
        Follow,
        Unfollow,
        AddServer,
        SignIn,
        RemoveServer,
    }

    /// The buttons that a key stands for, in the order of a controller's.
    #[qenum(MediaSpace)]
    enum Button {
        UpButton,
        DownButton,
        LeftButton,
        RightButton,
        ConfirmButton,
        BackButton,
        MenuButton,
        PreviousButton,
        NextButton,
        ActionButton,
        SmallerButton,
        LargerButton,
    }

    /// How the pages of a book are shown.
    #[qenum(MediaSpace)]
    enum PageLayout {
        OnePage,
        TwoPages,
        /// One as wide as the screen, read from its top to its bottom.
        FullWidth,
        /// One under the other.
        Strip,
    }

    /// The buttons over the pages of a book.
    #[qenum(MediaSpace)]
    enum Control {
        /// Where the reader is, over the others.
        Position,
        PreviousBook,
        NextBook,
        /// Back to where a jump left.
        Return,
        DisplayOfPages,
        Direction,
        Shift,
        /// The chapters of a novel.
        Contents,
        /// How the text of a novel looks.
        LookOfText,
    }

    /// The colours of a novel.
    #[qenum(MediaSpace)]
    enum Paper {
        DarkPaper,
        SepiaPaper,
        LightPaper,
    }

    /// What is seen of what is heard, and what is chosen over it.
    #[qenum(MediaSpace)]
    enum SoundFace {
        /// What plays, and what comes after it.
        CoverFace,
        WordsFace,
        QueueFace,
        ChaptersFace,
        SpeedFace,
        TimerFace,
    }

    /// The buttons under what is heard.
    #[qenum(MediaSpace)]
    enum SoundControl {
        Shuffle,
        PreviousPart,
        PlayOrPause,
        NextPart,
        Repeat,
        ShowWords,
        ShowQueue,
        ShowChapters,
        ChooseSpeed,
        ChooseTimer,
    }

    /// What is over a film.
    #[qenum(MediaSpace)]
    enum FilmFace {
        BareFace,
        ButtonsFace,
        /// Another place is looked for.
        SearchFace,
        SubtitlesFace,
        SecondSubtitlesFace,
        VoicesFace,
        EpisodesFace,
    }

    /// The buttons under a film.
    #[qenum(MediaSpace)]
    enum FilmControl {
        SkipIntro,
        StartOver,
        PlayFilm,
        NextEpisode,
        ShowEpisodes,
        ChooseSubtitles,
        ChooseVoices,
    }

    /// A line of the list of the voices, or of the subtitles.
    #[qenum(MediaSpace)]
    enum TrackRow {
        OneTrack,
        NoTrack,
        /// Opens the list of the subtitles that show with the others.
        SecondLanguage,
        ClearVoices,
        /// Shows those of the languages that were left out.
        AllLanguages,
    }

    /// Why a book did not open, or a podcast was not found.
    #[qenum(MediaSpace)]
    enum Trouble {
        NoTrouble,
        Damaged,
        Unsupported,
        Refused,
        Unreachable,
        Failed,
        /// The feed of the podcast to follow does not answer, or is none.
        NotFollowed,
        /// The podcasts that are followed are not kept as the player wants them.
        NotKept,
        /// The certificate of the server is not one that the system accepts.
        Untrusted,
        Starting,
        /// No podcast has this name, or nothing that is known answers at this address.
        NothingThere,
        /// The server does not let applications in with this account.
        NoTokens,
        ServersNotKept,
    }

    // SAFETY: the declarations below are generated into C++ by cxx-qt and implemented
    // in Rust.
    #[auto_cxx_name]
    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qml_uncreatable]
        #[qproperty(Shown, shown)]
        // Nothing was told yet of what the player has.
        #[qproperty(bool, waiting)]
        // What is typed, why nothing came of it, and whether an answer is waited for.
        #[qproperty(*mut TextEntryView, text_entry, READ = text_entry, CONSTANT)]
        #[qproperty(Trouble, search_trouble)]
        #[qproperty(bool, searching)]
        // What it is for, and the server where the player signs in with it.
        #[qproperty(Purpose, purpose)]
        #[qproperty(QString, server)]
        // What the page of a list holds, and what was typed to find it.
        #[qproperty(Listing, listing)]
        #[qproperty(QString, sought)]
        // A podcast is on its way among the others.
        #[qproperty(bool, following)]
        // The sections of each page: their `heading`, and their `entries`. What a page
        // showed last stays while another is over it.
        #[qproperty(QList_QVariant, home)]
        #[qproperty(QList_QVariant, medium)]
        #[qproperty(QList_QVariant, title)]
        #[qproperty(QList_QVariant, listed)]
        // The section and the entry that have the focus on each.
        #[qproperty(QPoint, home_focus)]
        #[qproperty(QPoint, medium_focus)]
        #[qproperty(QPoint, title_focus)]
        #[qproperty(QPoint, listed_focus)]
        // The media that have a page, and the one whose page is open.
        #[qproperty(QList_QVariant, media)]
        #[qproperty(Medium, open_medium)]
        // The title of the page: its `name`, `facts`, `summary`, `cover` and `medium`.
        #[qproperty(QMap_QString_QVariant, about)]
        // How many columns the grid of the page has, which the view says.
        #[qproperty(i32, columns)]
        // What is printed on the buttons, a `Controller.ButtonLabels`, and whether the
        // right one confirms.
        #[qproperty(i32, button_labels)]
        #[qproperty(bool, confirms_right)]
        // What is held repeats: the view calls `tick()` at each frame.
        #[qproperty(bool, ticking)]
        // A book is on its way.
        #[qproperty(bool, opening)]
        // Why the last one did not come, until the player has read it.
        #[qproperty(Trouble, trouble)]
        // The player is asked whether to remove the server of the page: the answer that has
        // the focus, 0 to keep it and 1 to remove it, or -1 when nothing is asked.
        #[qproperty(i32, removal_focus)]
        // The book that is read, as `crate::book` tells it; empty for none.
        #[qproperty(QMap_QString_QVariant, book)]
        // What is heard, as `crate::sound` tells it; empty for nothing.
        #[qproperty(QMap_QString_QVariant, sound)]
        // Its words, its queue or its chapters.
        #[qproperty(QList_QVariant, sound_entries)]
        // Where it is, in seconds.
        #[qproperty(f64, sound_place)]
        // The film that plays, as `crate::film` tells it; empty for none.
        #[qproperty(QMap_QString_QVariant, film)]
        // The lines of its open list, or the episodes of its series.
        #[qproperty(QList_QVariant, film_entries)]
        // Where it is, in seconds.
        #[qproperty(f64, film_place)]
        // What a `FilmPicture` shows.
        #[qproperty(QVariant, film_screen)]
        // The pages go on alone after the finger: the view calls `fly()` at each frame.
        #[qproperty(bool, flying)]
        type MediaSpace = super::MediaSpaceRust;

        /// The player asked to leave.
        #[qsignal]
        fn left(self: Pin<&mut MediaSpace>);

        /// A finger touched an entry.
        #[qinvokable]
        fn touch(self: Pin<&mut MediaSpace>, section: i32, entry: i32);
        /// A key of the keyboard went down or up.
        #[qinvokable]
        fn key(self: Pin<&mut MediaSpace>, button: Button, pressed: bool);
        #[qinvokable]
        fn tick(self: Pin<&mut MediaSpace>);
        #[qinvokable]
        fn go_to(self: Pin<&mut MediaSpace>, medium: Medium);
        #[qinvokable]
        fn go_back(self: Pin<&mut MediaSpace>);

        /// There is no page this way: a `Nudge.Direction`.
        #[qsignal]
        fn nudged(self: Pin<&mut MediaSpace>, direction: i32);
        /// This page is to be at the top of the strip.
        #[qsignal]
        fn placed(self: Pin<&mut MediaSpace>, page: i32);
        /// The strip is to move by most of a screen.
        #[qsignal]
        fn leapt(self: Pin<&mut MediaSpace>, down: bool);

        /// The pages of a spread, and where it is seen from when it comes to be read.
        #[qinvokable]
        fn spread_at(self: &MediaSpace, spread: i32) -> QMap_QString_QVariant;
        /// A page of a strip.
        #[qinvokable]
        fn strip_page_at(self: &MediaSpace, page: i32) -> QMap_QString_QVariant;
        /// The first page that is seen from a place of the bar, and the last.
        #[qinvokable]
        fn pages_at(self: &MediaSpace, place: i32) -> QPoint;
        /// An entry of the contents of a novel.
        #[qinvokable]
        fn entry_at(self: &MediaSpace, entry: i32) -> QMap_QString_QVariant;
        /// The size of the view of the pages, and how many pixels of the screen there
        /// are in each of its own.
        #[qinvokable]
        fn resize(self: Pin<&mut MediaSpace>, width: f64, height: f64, density: f64);
        /// A finger touched one of the buttons that are over the pages, or an entry of
        /// the contents.
        #[qinvokable]
        fn choose(self: Pin<&mut MediaSpace>, button: i32);
        /// A finger changes a setting of the text, to the next or the one before.
        #[qinvokable]
        fn change_text(self: Pin<&mut MediaSpace>, setting: i32, forward: bool);
        #[qinvokable]
        fn toggle_controls(self: Pin<&mut MediaSpace>);
        /// Goes on, or back, to what a side of the screen stands for.
        #[qinvokable]
        fn go_aside(self: Pin<&mut MediaSpace>, right: bool);
        #[qinvokable]
        fn turn_page(self: Pin<&mut MediaSpace>, forward: bool);
        #[qinvokable]
        fn zoom_at(self: Pin<&mut MediaSpace>, zoom: f64, x: f64, y: f64);
        /// Moves over an enlarged page.
        #[qinvokable]
        fn drag(self: Pin<&mut MediaSpace>, x: f64, y: f64);
        /// The finger leaves the page at this speed.
        #[qinvokable]
        fn throw_page(self: Pin<&mut MediaSpace>, x: f64, y: f64);
        /// A finger stops what it threw. Tells whether it was still moving.
        #[qinvokable]
        fn catch_page(self: Pin<&mut MediaSpace>) -> bool;
        #[qinvokable]
        fn fly(self: Pin<&mut MediaSpace>);
        #[qinvokable]
        fn seek_to(self: Pin<&mut MediaSpace>, place: i32);
        /// Back to the last page, from what comes after it.
        #[qinvokable]
        fn come_back(self: Pin<&mut MediaSpace>);
        /// The strip shows this page.
        #[qinvokable]
        fn see(self: Pin<&mut MediaSpace>, page: i32);
        /// The strip is pulled further than its end.
        #[qinvokable]
        fn end(self: Pin<&mut MediaSpace>);
        /// Shows what is heard.
        #[qinvokable]
        fn show_sound(self: Pin<&mut MediaSpace>);
        /// A finger touched one of the buttons under what is heard.
        #[qinvokable]
        fn touch_sound(self: Pin<&mut MediaSpace>, button: i32);
        #[qinvokable]
        fn touch_sound_entry(self: Pin<&mut MediaSpace>, entry: i32);
        /// Takes a song out of the queue.
        #[qinvokable]
        fn take_out(self: Pin<&mut MediaSpace>, upcoming: i32);
        /// Goes to this part of the song or of the chapter, from 0 to 1.
        #[qinvokable]
        fn seek_sound(self: Pin<&mut MediaSpace>, part: f64);

        /// A small picture of the film is made.
        #[qsignal]
        fn moment_made(self: Pin<&mut MediaSpace>, moment: i32);
        /// Its address, or an empty one until then.
        #[qinvokable]
        fn moment_at(self: &MediaSpace, moment: i32) -> QUrl;
        /// The size of the film on the screen, in pixels.
        #[qinvokable]
        fn fit_film(self: Pin<&mut MediaSpace>, width: f64, height: f64);
        /// A finger touched nothing but the film, at its left, at its right, or between.
        #[qinvokable]
        fn touch_film(self: Pin<&mut MediaSpace>, side: i32);
        /// It touched one of the buttons under the film.
        #[qinvokable]
        fn touch_film_button(self: Pin<&mut MediaSpace>, button: i32);
        /// It is on the bar at this place, in seconds, until `arriveInFilm()`.
        #[qinvokable]
        fn seek_film(self: Pin<&mut MediaSpace>, position: f64);
        #[qinvokable]
        fn arrive_in_film(self: Pin<&mut MediaSpace>, wanted: bool);
        #[qinvokable]
        fn touch_film_entry(self: Pin<&mut MediaSpace>, entry: i32);
        /// The entries are moved by a finger, and stay open.
        #[qinvokable]
        fn scroll_film_entries(self: Pin<&mut MediaSpace>);
        /// Takes what is offered over the film, or goes on with the film.
        #[qinvokable]
        fn answer_offer(self: Pin<&mut MediaSpace>, wanted: bool);
        /// The system shows something else.
        #[qinvokable]
        fn suspend_film(self: Pin<&mut MediaSpace>);

        fn text_entry(self: &MediaSpace) -> *mut TextEntryView;
        /// A key of the keyboard goes down or up while the player types.
        #[qinvokable]
        fn type_key(self: Pin<&mut MediaSpace>, key: Key, text: &QString, pressed: bool);
        /// A finger on the keyboard of the screen, whose sides are 0 and 1.
        #[qinvokable]
        fn touch_keyboard(
            self: Pin<&mut MediaSpace>,
            finger: i32,
            phase: TouchPhase,
            x: f64,
            y: f64,
        );
        /// A finger puts the caret at a position of the text.
        #[qinvokable]
        fn place_caret(self: Pin<&mut MediaSpace>, position: i32);

        /// The player has read why a book did not open, or a podcast was not followed.
        #[qinvokable]
        fn forget_trouble(self: Pin<&mut MediaSpace>);
        /// A finger answers whether to remove the server.
        #[qinvokable]
        fn answer_removal(self: Pin<&mut MediaSpace>, removes: bool);
    }

    impl cxx_qt::Threading for MediaSpace {}
}

pub use ffi::{MediaSpace, new_media_space};
