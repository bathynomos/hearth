import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import BathynomOS.Companion

// A game in a list: what it is, and the room that it takes.
RowLayout {
    id: root

    required property string title
    required property string system
    required property real size
    required property url cover

    spacing: Tokens.space3

    CoverPicture {
        Layout.preferredWidth: Tokens.thumbnail
        Layout.preferredHeight: Tokens.thumbnail
        cover: root.cover
    }
    Label {
        Layout.fillWidth: true
        text: root.title
        textFormat: Text.PlainText
        elide: Text.ElideRight
    }
    Label {
        text: Words.system(root.system)
        opacity: Tokens.quiet
    }
    Label {
        Layout.preferredWidth: Tokens.sizeColumn
        text: Words.size(root.size)
        opacity: Tokens.quiet
        horizontalAlignment: Text.AlignRight
    }
}
