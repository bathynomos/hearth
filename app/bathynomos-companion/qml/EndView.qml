import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import BathynomOS.Companion

// What was prepared, and what was not.
Item {
    id: root

    required property Preparation preparation

    readonly property var drive: preparation.drives[preparation.drive] ?? null

    ColumnLayout {
        anchors.centerIn: parent
        width: Math.min(parent.width - 2 * Tokens.space5, Tokens.column)
        height: Math.min(implicitHeight, parent.height - 2 * Tokens.space5)
        spacing: Tokens.space3

        Rectangle {
            readonly property bool anyReady: root.preparation.prepared > 0

            Layout.alignment: Qt.AlignHCenter
            implicitWidth: Tokens.bigGlyph
            implicitHeight: Tokens.bigGlyph
            radius: width / 2
            color: anyReady ? Look.palette.accent : Qt.alpha(Look.palette.windowText, Tokens.chosen)

            Glyph {
                anchors.centerIn: parent
                glyph: parent.anyReady ? "done" : "warning"
                size: parent.width / 2
                color: parent.anyReady ? Look.palette.highlightedText : Look.palette.windowText
            }
        }
        Label {
            Layout.fillWidth: true
            text: Words.ready(root.preparation.prepared, root.drive?.name ?? "")
            textFormat: Text.PlainText
            font.pointSize: Application.font.pointSize * Tokens.heading
            font.weight: Tokens.strong
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
        }
        Label {
            Layout.fillWidth: true
            // A folder of the computer, whose room is not told, goes into no console.
            visible: root.preparation.prepared > 0 && root.drive?.free >= 0
            text: Words.plugItIn
            opacity: Tokens.quiet
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
        }
        ActionButton {
            Layout.alignment: Qt.AlignHCenter
            Layout.topMargin: Tokens.space2
            text: Words.prepareOthers
            glyph: "prepare"
            onClicked: root.preparation.startOver()
        }
        ProblemList {
            Layout.fillWidth: true
            Layout.topMargin: Tokens.space5
            problems: root.preparation.problems
            heading: Words.notPrepared(root.preparation.problems.length)
        }
    }
}
