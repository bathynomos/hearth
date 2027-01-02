import QtQuick
import QtQuick.Controls.impl
import QtQuick.Templates as T
import BathynomOS.Gnome

T.CheckBox {
    id: control

    implicitWidth: implicitContentWidth + leftPadding + rightPadding
    implicitHeight: Math.max(implicitContentHeight, implicitIndicatorHeight) + topPadding + bottomPadding
    padding: Tokens.spacing
    spacing: Tokens.spacing
    opacity: enabled ? 1 : Tokens.disabled

    indicator: Rectangle {
        implicitWidth: Tokens.checkSize
        implicitHeight: Tokens.checkSize
        x: control.mirrored ? control.width - width - control.rightPadding : control.leftPadding
        y: (control.height - height) / 2
        radius: Tokens.checkRadius
        color: control.checked ? Tokens.accent : "transparent"
        border.width: control.visualFocus || !control.checked ? Tokens.ring : 0
        border.color: control.visualFocus ? Tokens.faded(Tokens.accent, Tokens.disabled) : Tokens.faded(Tokens.text, Tokens.trough)

        ColorImage {
            anchors.centerIn: parent
            visible: control.checked
            source: "qrc:/qt-project.org/imports/QtQuick/Controls/Basic/images/check.png"
            sourceSize.width: Tokens.iconSize
            sourceSize.height: Tokens.iconSize
            color: Tokens.accentText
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
