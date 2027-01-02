import QtQuick
import BathynomOS.Companion

// What belongs together.
Rectangle {
    id: root

    radius: Tokens.radius
    color: Look.palette.base
    border.width: Tokens.line
    border.color: Qt.alpha(Look.palette.windowText, Tokens.outline)
}
