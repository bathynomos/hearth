import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import BathynomOS.Companion

// A setting: what it is, and what changes it.
RowLayout {
    id: root

    property string glyph
    required property string title
    property string text
    // What changes it, at the end.
    default property alias controls: end.data

    spacing: Tokens.space3

    Glyph {
        Layout.leftMargin: Tokens.space4
        // Without one, the text stays in line with that of the other settings.
        opacity: root.glyph ? 1 : 0
        glyph: root.glyph
    }
    ColumnLayout {
        Layout.fillWidth: true
        Layout.topMargin: Tokens.space3
        Layout.bottomMargin: Tokens.space3
        spacing: 0

        Label {
            Layout.fillWidth: true
            text: root.title
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
        }
        Label {
            Layout.fillWidth: true
            visible: text
            text: root.text
            textFormat: Text.PlainText
            opacity: Tokens.quiet
            wrapMode: Text.Wrap
        }
    }
    RowLayout {
        id: end

        Layout.rightMargin: Tokens.space4
        spacing: Tokens.space2
    }
}
