//! Builds the `BathynomOS.Gnome` QML module, and exports it to the programs that take its look.

use std::error::Error;

use cxx_qt_build::{CxxQtBuilder, QmlFile, QmlModule};

fn main() -> Result<(), Box<dyn Error>> {
    bathynomos_qt_build::forget_types_of_last_build("BathynomOS.Gnome")?;
    let module = QmlModule::new("BathynomOS.Gnome")
        .depend("QtQuick")
        .depend("QtQuick.Templates")
        .qml_file(QmlFile::from("qml/Tokens.qml").singleton(true))
        .qml_file("qml/ApplicationWindow.qml")
        .qml_file("qml/Button.qml")
        .qml_file("qml/CheckBox.qml")
        .qml_file("qml/ComboBox.qml")
        .qml_file("qml/Dialog.qml")
        .qml_file("qml/DialogButtonBox.qml")
        .qml_file("qml/ItemDelegate.qml")
        .qml_file("qml/ProgressBar.qml")
        .qml_file("qml/Switch.qml")
        .qml_file("qml/TextField.qml");
    CxxQtBuilder::new_qml_module(module)
        .qt_module("Quick")
        .qt_module("QuickControls2")
        .build()
        .export();
    println!("cargo:rerun-if-changed=qml");
    Ok(())
}
