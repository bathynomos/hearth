import QtQuick
import QtQuick.Controls.impl
import QtQuick.Templates as T
import BathynomOS.Gnome

T.Switch {
    id: control

    implicitWidth: implicitContentWidth + leftPadding + rightPadding
    implicitHeight: Math.max(implicitContentHeight, implicitIndicatorHeight) + topPadding + bottomPadding
    padding: Tokens.spacing
    spacing: Tokens.spacing
    opacity: enabled ? 1 : Tokens.disabled

    indicator: Rectangle {
        implicitWidth: Tokens.switchWidth
        implicitHeight: Tokens.switchHeight
        x: control.mirrored ? control.width - width - control.rightPadding : control.leftPadding
        y: (control.height - height) / 2
        radius: height / 2
        color: control.checked ? Tokens.accent : Tokens.fill(control, Tokens.trough)
        border.width: control.visualFocus ? Tokens.ring : 0
        border.color: Tokens.faded(Tokens.accent, Tokens.disabled)

        Rectangle {
            x: Tokens.knobMargin + control.visualPosition * (parent.width - width - 2 * Tokens.knobMargin)
            y: Tokens.knobMargin
            width: height
            height: parent.height - 2 * Tokens.knobMargin
            radius: height / 2
            color: control.checked ? Tokens.accentText : Tokens.knob

            Behavior on x {
                enabled: !control.pressed

                NumberAnimation {
                    duration: Tokens.fast
                }
            }
        }
    }
    contentItem: CheckLabel {
        leftPadding: control.mirrored ? 0 : control.indicator.width + (control.text ? control.spacing : 0)
        rightPadding: control.mirrored ? control.indicator.width + (control.text ? control.spacing : 0) : 0
        text: control.text
        font: control.font
        color: Tokens.text
    }
}
