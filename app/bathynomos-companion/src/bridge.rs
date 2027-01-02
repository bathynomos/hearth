//! The QObjects `Preparation` and `Options`, implemented in `crate::preparation` and
//! `crate::options`: their declarations to C++ are unsafe code.

#![allow(unsafe_code)]

use crate::options::OptionsRust;
use crate::preparation::PreparationRust;

#[cxx_qt::bridge]
pub mod ffi {
    // SAFETY: Qt's own class, declared as cxx-qt requires for a base class.
    unsafe extern "C++Qt" {
        include!(<QtCore/QAbstractListModel>);
        #[qobject]
        type QAbstractListModel;
    }

    // SAFETY: types from cxx-qt-lib, declared with the headers that define them.
    unsafe extern "C++" {
        include!("cxx-qt-lib/qbytearray.h");
        include!("cxx-qt-lib/qhash.h");
        type QHash_i32_QByteArray = cxx_qt_lib::QHash<cxx_qt_lib::QHashPair_i32_QByteArray>;
        include!("cxx-qt-lib/qlist.h");
        type QList_i32 = cxx_qt_lib::QList<i32>;
        type QList_QUrl = cxx_qt_lib::QList<cxx_qt_lib::QUrl>;
        type QList_QVariant = cxx_qt_lib::QList<cxx_qt_lib::QVariant>;
        include!("cxx-qt-lib/qmodelindex.h");
        type QModelIndex = cxx_qt_lib::QModelIndex;
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
        include!("cxx-qt-lib/qurl.h");
        type QUrl = cxx_qt_lib::QUrl;
        include!("cxx-qt-lib/qvariant.h");
        type QVariant = cxx_qt_lib::QVariant;
    }

    // The enums are reached in QML as `Preparation.<value>`.

    /// What the page shows.
    #[qenum(Preparation)]
    enum Stage {
        /// Nothing was added yet.
        Empty,
        /// The games, to check and to change.
        Listed,
        Working,
        Ended,
    }

    /// Where a game is in the work.
    #[qenum(Preparation)]
    enum Step {
        Idle,
        Current,
        Waiting,
    }

    /// Why something was not prepared.
    #[qenum(Preparation)]
    enum Problem {
        Damaged,
        Encrypted,
        Unknown,
        Unreadable,
        Changed,
        AlreadyThere,
        SameGame,
        TooManyFiles,
        NoTitle,
        WrongPicture,
        WrongPatch,
        OutputInGame,
        NoRoom,
        NotWritten,
        /// A plugin says why, in the words that come with this.
        Said,
        /// The name of the plugin comes with these.
        PluginFailed,
        NotForThisComputer,
        Unfinished,
        NotTogether,
    }

    /// Why a plugin was not added.
    #[qenum(Options)]
    enum Refusal {
        None,
        NotAPlugin,
        Damaged,
        TooLarge,
        /// Its manifest says something wrong: `detail` is for whoever wrote it.
        Invalid,
        NotKept,
    }

    // SAFETY: the declarations below are generated into C++ by cxx-qt and implemented in Rust
    // in `crate::preparation`.
    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The games that the player adds, as a model, and their preparation.
        #[qobject]
        #[qml_element]
        #[base = QAbstractListModel]
        #[qproperty(Stage, stage, READ, NOTIFY)]
        #[qproperty(bool, looking, READ, NOTIFY)]
        #[qproperty(i32, count, READ = count, NOTIFY = games_changed)]
        #[qproperty(i32, chosen, READ = chosen, NOTIFY = games_changed)]
        #[qproperty(f64, size, READ = size, NOTIFY = games_changed)]
        #[qproperty(QList_QVariant, problems, READ, NOTIFY)]
        #[qproperty(QList_QVariant, drives, READ, NOTIFY)]
        #[qproperty(i32, drive, READ, NOTIFY)]
        #[qproperty(i32, current, READ, NOTIFY)]
        #[qproperty(i32, place, READ, NOTIFY)]
        #[qproperty(f64, share, READ, NOTIFY)]
        #[qproperty(i32, seconds_left, READ, NOTIFY)]
        #[qproperty(i32, prepared, READ, NOTIFY)]
        #[qproperty(QList_QVariant, missing, READ, NOTIFY)]
        type Preparation = super::PreparationRust;

        #[qsignal]
        fn games_changed(self: Pin<&mut Preparation>);

        fn count(self: &Preparation) -> i32;
        fn chosen(self: &Preparation) -> i32;
        /// The bytes of the games chosen.
        fn size(self: &Preparation) -> f64;

        /// Looks for games in files and folders.
        #[qinvokable]
        fn add(self: Pin<&mut Preparation>, places: &QList_QUrl);
        #[qinvokable]
        fn choose(self: Pin<&mut Preparation>, row: i32, chosen: bool);
        /// An empty title, picture or patch is none of the player's.
        #[qinvokable]
        fn rename(self: Pin<&mut Preparation>, row: i32, title: &QString);
        #[qinvokable]
        fn cover(self: Pin<&mut Preparation>, row: i32, picture: &QUrl);
        #[qinvokable]
        fn patch(self: Pin<&mut Preparation>, row: i32, patch: &QUrl);
        /// Chooses another of the `ways` that plugins have to make a game.
        #[qinvokable]
        fn choose_way(self: Pin<&mut Preparation>, row: i32, way: i32);
        /// Adds files to those that plugins turn into one game.
        #[qinvokable]
        fn join(self: Pin<&mut Preparation>, row: i32, files: &QList_QUrl);
        /// Looks at which drives are there.
        #[qinvokable]
        fn refresh_drives(self: Pin<&mut Preparation>);
        #[qinvokable]
        fn choose_drive(self: Pin<&mut Preparation>, drive: i32);
        /// Adds a folder to the drives, and chooses it.
        #[qinvokable]
        fn choose_folder(self: Pin<&mut Preparation>, folder: &QUrl);
        /// Starts the work, unless plugins need files that they do not have: these are in
        /// `missing` then.
        #[qinvokable]
        fn prepare(self: Pin<&mut Preparation>);
        /// Gives a plugin the file at this place of `missing`.
        #[qinvokable]
        fn give(self: Pin<&mut Preparation>, missing: i32, file: &QUrl);
        /// Starts the work without the games that need what is missing.
        #[qinvokable]
        fn prepare_others(self: Pin<&mut Preparation>);
        #[qinvokable]
        fn stop(self: Pin<&mut Preparation>);
        /// Forgets the games, for others.
        #[qinvokable]
        fn start_over(self: Pin<&mut Preparation>);

        #[cxx_override]
        fn row_count(self: &Preparation, parent: &QModelIndex) -> i32;
        #[cxx_override]
        fn data(self: &Preparation, index: &QModelIndex, role: i32) -> QVariant;
        #[cxx_override]
        fn role_names(self: &Preparation) -> QHash_i32_QByteArray;

        #[inherit]
        fn begin_insert_rows(
            self: Pin<&mut Preparation>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        fn end_insert_rows(self: Pin<&mut Preparation>);
        #[inherit]
        fn begin_remove_rows(
            self: Pin<&mut Preparation>,
            parent: &QModelIndex,
            first: i32,
            last: i32,
        );
        #[inherit]
        fn end_remove_rows(self: Pin<&mut Preparation>);
        #[inherit]
        fn begin_reset_model(self: Pin<&mut Preparation>);
        #[inherit]
        fn end_reset_model(self: Pin<&mut Preparation>);
        #[inherit]
        fn index(self: &Preparation, row: i32, column: i32, parent: &QModelIndex) -> QModelIndex;
        #[inherit]
        #[qsignal]
        fn data_changed(
            self: Pin<&mut Preparation>,
            top_left: &QModelIndex,
            bottom_right: &QModelIndex,
            roles: &QList_i32,
        );
    }

    impl cxx_qt::Threading for Preparation {}

    // SAFETY: the declarations below are generated into C++ by cxx-qt and implemented in Rust
    // in `crate::options`.
    #[auto_cxx_name]
    unsafe extern "RustQt" {
        /// The settings of the app, and the plugins that the player added.
        #[qobject]
        #[qml_element]
        #[qml_singleton]
        #[qproperty(bool, available, READ, CONSTANT)]
        #[qproperty(bool, developer, READ, WRITE = choose_developer, NOTIFY)]
        #[qproperty(QList_QVariant, plugins, READ, NOTIFY)]
        #[qproperty(bool, adding, READ, NOTIFY)]
        #[qproperty(Refusal, refusal, READ, NOTIFY)]
        #[qproperty(QString, detail, READ, NOTIFY)]
        type Options = super::OptionsRust;

        fn choose_developer(self: Pin<&mut Options>, developer: bool);
        #[qinvokable]
        fn add_plugin(self: Pin<&mut Options>, archive: &QUrl);
        #[qinvokable]
        fn remove_plugin(self: Pin<&mut Options>, plugin: &QString);
        #[qinvokable]
        fn use_plugin(self: Pin<&mut Options>, plugin: &QString, used: bool);
        /// Gives a value to an option of a plugin.
        #[qinvokable]
        fn choose_option(
            self: Pin<&mut Options>,
            plugin: &QString,
            option: &QString,
            value: &QVariant,
        );
        /// Gives a plugin a file that it asks for; an empty one takes it back.
        #[qinvokable]
        fn give_file(self: Pin<&mut Options>, plugin: &QString, asked: &QString, file: &QUrl);
        /// Reads the plugins again, whose files may have moved.
        #[qinvokable]
        fn refresh_plugins(self: Pin<&mut Options>);
    }

    impl cxx_qt::Threading for Options {}
}
