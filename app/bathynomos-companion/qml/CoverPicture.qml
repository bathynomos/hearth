import QtQuick
import BathynomOS.Companion

// The cover of a game, or the place for one.
Item {
    id: root

    required property url cover

    Rectangle {
        anchors.fill: parent
        visible: picture.status !== Image.Ready
        radius: Math.min(Tokens.radius, width / 8)
        color: Qt.alpha(Look.palette.windowText, Tokens.chosen)

        Glyph {
            anchors.centerIn: parent
            glyph: "picture"
            size: Math.max(Tokens.space4, root.width / 4)
            opacity: Tokens.off
        }
    }
    Image {
        id: picture

        anchors.fill: parent
        source: root.cover
        sourceSize.width: root.width * Screen.devicePixelRatio
        fillMode: Image.PreserveAspectFit
        asynchronous: true
        // The player can give another picture under the same name.
        cache: false
    }
}
