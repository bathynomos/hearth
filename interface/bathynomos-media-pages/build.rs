//! Builds the `BathynomOS.Media` QML module, and exports it to the programs that show
//! its pages.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::{env, fs};

use cxx_qt_build::{CxxQtBuilder, QmlFile, QmlModule};

fn main() -> Result<(), Box<dyn Error>> {
    bathynomos_qt_build::forget_types_of_last_build("BathynomOS.Media")?;
    bathynomos_qt_build::compile_translations()?;
    list_names_of_languages()?;
    let module = QmlModule::new("BathynomOS.Media")
        .depend("QtQuick")
        .depend("QtQuick.Shapes")
        .depend("BathynomOS.Design")
        .qml_file("qml/Artwork.qml")
        .qml_file("qml/BookContents.qml")
        .qml_file("qml/BookControls.qml")
        .qml_file("qml/BookEnd.qml")
        .qml_file("qml/BookView.qml")
        .qml_file("qml/BookText.qml")
        .qml_file("qml/CoverArt.qml")
        .qml_file("qml/EntryRow.qml")
        .qml_file("qml/Fade.qml")
        .qml_file("qml/FilmControls.qml")
        .qml_file("qml/FilmMoments.qml")
        .qml_file("qml/FilmOffer.qml")
        .qml_file("qml/FilmTracks.qml")
        .qml_file("qml/FilmView.qml")
        .qml_file("qml/HomePage.qml")
        .qml_file(QmlFile::from("qml/KeyWords.qml").singleton(true))
        .qml_file("qml/MediaTile.qml")
        .qml_file("qml/MediaView.qml")
        .qml_file("qml/MediumPage.qml")
        .qml_file("qml/MediumTile.qml")
        .qml_file("qml/Moment.qml")
        .qml_file("qml/PagePicture.qml")
        .qml_file("qml/PlayingBar.qml")
        .qml_file("qml/ProgressLine.qml")
        .qml_file("qml/SearchPage.qml")
        .qml_file("qml/SectionList.qml")
        .qml_file("qml/SeekBar.qml")
        .qml_file("qml/SmallPages.qml")
        .qml_file("qml/SoundView.qml")
        .qml_file("qml/SpreadPages.qml")
        .qml_file("qml/StripPages.qml")
        .qml_file("qml/TileRow.qml")
        .qml_file("qml/TitlePage.qml")
        .qml_file("qml/TitleWords.qml")
        .qml_file("qml/Waiting.qml")
        .qml_file(QmlFile::from("qml/Words.qml").singleton(true));
    CxxQtBuilder::new_qml_module(module)
        // Only the directory of the headers: cxx-qt-build watches it for changes, and
        // writes `.qmlls.ini` at the root, so the second build would start over.
        .crate_include_root(Some("cpp".to_owned()))
        .qt_module("Quick")
        .file("src/bridge.rs")
        .file("src/pictures.rs")
        .file("src/screen.rs")
        .cpp_file("cpp/chip.cpp")
        .cpp_file("cpp/film_screen.h")
        .cpp_file("cpp/film_screen.cpp")
        .cpp_file("cpp/pictures.cpp")
        .build()
        .export();
    println!("cargo:rerun-if-changed=qml");
    Ok(())
}

/// Lists the names of all the languages in each of those of the pages, `NAMES`, for
/// `src/language.rs`.
fn list_names_of_languages() -> Result<(), Box<dyn Error>> {
    let directory = Path::new(&env::var("CARGO_MANIFEST_DIR")?).join("cldr");
    println!("cargo:rerun-if-changed=cldr");
    let mut files: Vec<PathBuf> = fs::read_dir(directory)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()?;
    files.sort();
    let list: String = files
        .iter()
        .filter_map(|file| {
            let locale = file.file_stem()?.to_str()?;
            Some(format!("({locale:?}, include_bytes!({file:?})),\n"))
        })
        .collect();
    let out = Path::new(&env::var("OUT_DIR")?).join("names.rs");
    fs::write(
        out,
        format!("static NAMES: &[(&str, &[u8])] = &[\n{list}];\n"),
    )?;
    Ok(())
}
