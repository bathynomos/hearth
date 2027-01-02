import QtQuick
import QtQuick.Controls
import QtQuick.Templates as T
import BathynomOS.Gnome

T.Dialog {
    id: control

    implicitWidth: Math.max(implicitContentWidth + leftPadding + rightPadding, implicitHeaderWidth, implicitFooterWidth)
    implicitHeight: implicitContentHeight + topPadding + bottomPadding + implicitHeaderHeight + implicitFooterHeight
    padding: 2 * Tokens.margin

    header: Label {
        visible: control.title
        text: control.title
        font.weight: Tokens.strong
        topPadding: 2 * Tokens.margin
        horizontalAlignment: Text.AlignHCenter
        elide: Label.ElideRight
    }
    footer: DialogButtonBox {
        visible: count > 0
    }
    background: Rectangle {
        radius: Tokens.dialogRadius
        color: Tokens.dialog
        border.width: Tokens.line
        border.color: Tokens.faded(Tokens.text, Tokens.trough)
    }
    T.Overlay.modal: Rectangle {
        color: Tokens.shade
    }
}
