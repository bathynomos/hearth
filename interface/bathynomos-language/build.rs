//! Builds what asks Qt for the languages of the system.

use cxx_qt_build::CxxQtBuilder;

fn main() {
    CxxQtBuilder::new()
        .crate_include_root(Some("cpp".to_owned()))
        .file("src/lib.rs")
        .cpp_file("cpp/language.cpp")
        .build()
        .export();
}
