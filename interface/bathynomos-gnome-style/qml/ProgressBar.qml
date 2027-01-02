import QtQuick
import QtQuick.Templates as T
import BathynomOS.Gnome

T.ProgressBar {
    id: control

    implicitWidth: implicitBackgroundWidth
    implicitHeight: Tokens.barHeight

    background: Rectangle {
        implicitWidth: Tokens.fieldWidth
        radius: height / 2
        color: Tokens.faded(Tokens.text, Tokens.trough)
    }
    contentItem: Item {
        Rectangle {
            x: control.mirrored ? parent.width - width : 0
            width: Math.max(height, control.position * parent.width)
            height: parent.height
            radius: height / 2
            color: Tokens.accent
        }
    }
}
