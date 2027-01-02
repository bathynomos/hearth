pragma Singleton

import QtQuick

// The look of the system, as the window has it from the style of Qt Quick Controls.
QtObject {
    property string style
    property Palette palette

    // The icons are drawn as those of the system.
    readonly property string icons: style === "FluentWinUI3" ? "fluent" : style === "Material" ? "material" : "phosphor"

    function icon(name: string): url {
        return name ? `qrc:/qt/qml/BathynomOS/Companion/assets/icons/${icons}/${name}.svg` : "";
    }
}
