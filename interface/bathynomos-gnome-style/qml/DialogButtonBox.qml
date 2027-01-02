import QtQuick
import QtQuick.Templates as T
import BathynomOS.Gnome

T.DialogButtonBox {
    id: control

    implicitWidth: contentWidth + leftPadding + rightPadding
    implicitHeight: Tokens.buttonHeight + topPadding + bottomPadding
    contentWidth: (contentItem as ListView)?.contentWidth ?? 0
    spacing: Tokens.margin
    padding: 2 * Tokens.margin
    topPadding: 0
    alignment: count === 1 ? Qt.AlignRight : undefined
    delegate: Button {}

    contentItem: ListView {
        model: control.contentModel
        spacing: control.spacing
        orientation: ListView.Horizontal
        boundsBehavior: Flickable.StopAtBounds
        snapMode: ListView.SnapToItem
    }
}
