import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQuick.Shapes
import BathynomOS.Companion

// Where the games are dropped.
ColumnLayout {
    id: root

    required property bool looking
    required property var problems
    required property bool dropping

    signal folderAsked
    signal filesAsked

    spacing: Tokens.space4

    Label {
        Layout.margins: Tokens.space5
        Layout.bottomMargin: 0
        text: Words.prepareGames
        font.pointSize: Application.font.pointSize * Tokens.title
        font.weight: Tokens.strong
    }
    Item {
        Layout.fillWidth: true
        Layout.fillHeight: true
        Layout.margins: Tokens.space5
        Layout.topMargin: 0

        Shape {
            id: frame

            anchors.fill: parent

            ShapePath {
                fillColor: root.dropping ? Qt.alpha(Look.palette.highlight, Tokens.chosen) : "transparent"
                strokeColor: root.dropping ? Look.palette.highlight : Qt.alpha(Look.palette.windowText, Tokens.off)
                strokeWidth: Tokens.line
                strokeStyle: ShapePath.DashLine
                dashPattern: [2 * Tokens.dash, Tokens.dash]

                PathRectangle {
                    width: frame.width
                    height: frame.height
                    radius: Tokens.radius
                }
            }
        }
        ColumnLayout {
            anchors.centerIn: parent
            width: Math.min(parent.width - 2 * Tokens.space5, Tokens.column)
            spacing: Tokens.space3

            BusyIndicator {
                Layout.alignment: Qt.AlignHCenter
                visible: root.looking
            }
            Glyph {
                Layout.alignment: Qt.AlignHCenter
                visible: !root.looking
                glyph: "drop"
                size: Tokens.bigGlyph
            }
            Label {
                Layout.fillWidth: true
                text: root.looking ? Words.looking : Words.dropGames
                font.pointSize: Application.font.pointSize * Tokens.heading
                font.weight: Tokens.strong
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
            }
            Label {
                Layout.fillWidth: true
                text: Words.whatItDoes
                opacity: Tokens.quiet
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.Wrap
            }
            RowLayout {
                Layout.alignment: Qt.AlignHCenter
                Layout.topMargin: Tokens.space2
                spacing: Tokens.space2

                ActionButton {
                    text: Words.chooseFolder
                    glyph: "folder"
                    highlighted: true
                    onClicked: root.folderAsked()
                }
                ActionButton {
                    text: Words.chooseFiles
                    glyph: "files"
                    onClicked: root.filesAsked()
                }
            }
            ProblemList {
                Layout.fillWidth: true
                Layout.topMargin: Tokens.space4
                problems: root.problems
                heading: Words.notAdded(root.problems.length)
            }
        }
    }
}
