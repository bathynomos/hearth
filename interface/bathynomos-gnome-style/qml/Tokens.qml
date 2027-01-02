pragma Singleton

import QtQuick

// The values of libadwaita 1.8, light and dark.
QtObject {
    readonly property bool dark: Qt.styleHints.colorScheme === Qt.Dark

    readonly property color window: dark ? "#222226" : "#fafafb"
    readonly property color view: dark ? "#1d1d20" : "#ffffff"
    readonly property color dialog: dark ? "#36363a" : "#fafafb"
    readonly property color text: dark ? "#ffffff" : Qt.rgba(0, 0, 0.024, 0.8)
    readonly property color accent: "#3584e4"
    readonly property color accentText: "#ffffff"
    readonly property color shade: Qt.rgba(0, 0, 0, 0.3)
    readonly property color knob: dark ? "#d2d2d2" : "#ffffff"

    readonly property real pressed: 0.3
    readonly property real hovered: 0.15
    readonly property real filled: 0.1
    readonly property real hinted: 0.07
    readonly property real trough: 0.15
    readonly property real disabled: 0.5

    readonly property int buttonHeight: 34
    readonly property int buttonMargin: 17
    readonly property int margin: 12
    readonly property int spacing: 6
    readonly property int radius: 9
    readonly property int dialogRadius: 15
    readonly property int checkSize: 20
    readonly property int checkRadius: 6
    readonly property int iconSize: 16
    readonly property int rowHeight: 42
    readonly property int switchWidth: 46
    readonly property int switchHeight: 26
    readonly property int knobMargin: 3
    readonly property int barHeight: 8
    readonly property int fieldWidth: 240
    readonly property int line: 1
    readonly property int ring: 2
    readonly property int fast: 150

    readonly property int strong: Font.Bold

    // `color` drawn with this much of its own opacity.
    function faded(color: color, opacity: real): color {
        return Qt.rgba(color.r, color.g, color.b, color.a * opacity);
    }

    // The background of something that can be pressed.
    function fill(control: var, resting: real): color {
        return faded(text, control.down ? pressed : control.hovered ? hovered : resting);
    }
}
