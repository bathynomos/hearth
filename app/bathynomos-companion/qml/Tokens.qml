pragma Singleton

import QtQuick

// The sizes of the app. The colours and the type are those of the style.
QtObject {
    readonly property int windowWidth: 1120
    readonly property int windowHeight: 740
    readonly property int smallestWidth: 860
    readonly property int smallestHeight: 560

    readonly property int space1: 4
    readonly property int space2: 8
    readonly property int space3: 12
    readonly property int space4: 16
    readonly property int space5: 24
    readonly property int space6: 32

    readonly property int sidebar: 224
    readonly property int pane: 272
    readonly property int bar: 60
    readonly property int row: 46
    readonly property int destination: 300
    readonly property int column: 560
    readonly property int sizeColumn: 72

    readonly property int thumbnail: 32
    readonly property int picture: 84
    readonly property int cover: 200

    readonly property int glyph: 20
    readonly property int bigGlyph: 56

    readonly property int radius: 8
    readonly property int line: 1
    readonly property int dash: 2

    readonly property real title: 1.8
    readonly property real heading: 1.25
    readonly property real small: 0.9

    readonly property real sunken: 0.03
    readonly property real chosen: 0.08
    readonly property real outline: 0.12
    readonly property real quiet: 0.7
    readonly property real off: 0.4

    readonly property int strong: Font.DemiBold

    readonly property int drivesEvery: 2000
}
