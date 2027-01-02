import QtQuick
import QtQuick.Controls
import BathynomOS.Companion

// A button that says what it does, with its icon.
Button {
    property string glyph

    icon.source: Look.icon(glyph)
    icon.width: Tokens.glyph
    icon.height: Tokens.glyph
}
