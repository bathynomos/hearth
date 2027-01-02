import QtQuick
import QtQuick.Controls.impl
import QtQuick.Templates as T
import BathynomOS.Gnome

T.TextField {
    id: control

    implicitWidth: Tokens.fieldWidth
    implicitHeight: Tokens.buttonHeight
    leftPadding: Tokens.margin
    rightPadding: Tokens.margin
    verticalAlignment: TextInput.AlignVCenter
    color: Tokens.text
    selectionColor: Tokens.accent
    selectedTextColor: Tokens.accentText
    placeholderTextColor: Tokens.faded(Tokens.text, Tokens.disabled)

    background: Rectangle {
        radius: Tokens.radius
        color: Tokens.faded(Tokens.text, Tokens.filled)
        border.width: control.activeFocus ? Tokens.ring : 0
        border.color: Tokens.faded(Tokens.accent, Tokens.disabled)
    }

    PlaceholderText {
        anchors.fill: parent
        anchors.leftMargin: control.leftPadding
        visible: !control.length && !control.preeditText
        text: control.placeholderText
        font: control.font
        color: control.placeholderTextColor
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
    }
}
