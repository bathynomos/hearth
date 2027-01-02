import QtQuick
import QtQuick.Shapes
import BathynomOS.Design

// A code that a phone scans. Its squares are whole pixels, and it is dark on light in every
// theme: many phones do not read the contrary.
Rectangle {
    id: root

    required property string text
    // The side of the square that it may fill.
    required property real room

    readonly property int count: QrCodes.size(text)
    readonly property int square: count > 0 ? Math.floor(room / count) : 0

    implicitWidth: count * square
    implicitHeight: implicitWidth
    color: Tokens.codeLight

    Shape {
        // Without smoothing, which would blur the edges of the squares between two pixels.
        preferredRendererType: Shape.GeometryRenderer

        ShapePath {
            scale: Qt.size(root.square, root.square)
            fillColor: Tokens.codeDark
            strokeWidth: -1

            PathSvg {
                path: QrCodes.path(root.text)
            }
        }
    }
}
