import QtQuick
import QtQuick.Controls.impl
import QtQuick.Templates as T
import BathynomOS.Gnome

T.ItemDelegate {
    id: control

    implicitWidth: implicitContentWidth + leftPadding + rightPadding
    implicitHeight: Math.max(Tokens.rowHeight, implicitContentHeight + topPadding + bottomPadding)
    horizontalPadding: Tokens.margin
    spacing: Tokens.margin
    icon.width: Tokens.iconSize
    icon.height: Tokens.iconSize
    icon.color: Tokens.text

    contentItem: IconLabel {
        alignment: Qt.AlignLeft | Qt.AlignVCenter
        spacing: control.spacing
        mirrored: control.mirrored
        display: control.display
        icon: control.icon
        text: control.text
        font: control.font
        color: Tokens.text
    }
    background: Rectangle {
        radius: Tokens.radius
        color: Tokens.fill(control, control.highlighted ? Tokens.filled : 0)
        border.width: control.visualFocus ? Tokens.ring : 0
        border.color: Tokens.faded(Tokens.accent, Tokens.disabled)
    }
}
