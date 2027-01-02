import QtQuick
import QtQuick.Controls.impl
import QtQuick.Templates as T
import BathynomOS.Gnome

T.Button {
    id: control

    readonly property color ink: highlighted ? Tokens.accentText : Tokens.text

    implicitWidth: implicitContentWidth + leftPadding + rightPadding
    implicitHeight: Tokens.buttonHeight
    horizontalPadding: Tokens.buttonMargin
    spacing: Tokens.spacing
    opacity: enabled ? 1 : Tokens.disabled
    icon.width: Tokens.iconSize
    icon.height: Tokens.iconSize
    icon.color: ink
    font.weight: Tokens.strong

    contentItem: IconLabel {
        spacing: control.spacing
        mirrored: control.mirrored
        display: control.display
        icon: control.icon
        text: control.text
        font: control.font
        color: control.ink
    }
    background: Rectangle {
        radius: Tokens.radius
        color: control.highlighted ? Tokens.accent : control.flat ? Tokens.fill(control, 0) : Tokens.fill(control, Tokens.filled)
        border.width: control.visualFocus ? Tokens.ring : 0
        border.color: Tokens.faded(Tokens.accent, Tokens.disabled)

        Rectangle {
            anchors.fill: parent
            visible: control.highlighted && (control.hovered || control.down)
            radius: parent.radius
            color: Tokens.faded(control.down ? Tokens.view : Tokens.accentText, Tokens.filled)
        }
    }
}
