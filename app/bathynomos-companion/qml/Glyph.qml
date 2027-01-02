import QtQuick
import QtQuick.Controls.impl
import BathynomOS.Companion

// An icon, in the colour of the text beside it.
IconImage {
    id: root

    required property string glyph
    property int size: Tokens.glyph

    source: Look.icon(glyph)
    sourceSize.width: size
    sourceSize.height: size
    color: Look.palette.windowText
}
