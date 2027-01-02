pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import BathynomOS.Companion

// What could not be added or prepared, and why.
ColumnLayout {
    id: root

    required property var problems
    required property string heading

    visible: problems.length > 0
    spacing: Tokens.space2

    Label {
        Layout.fillWidth: true
        text: root.heading
        font.weight: Tokens.strong
        elide: Text.ElideRight
    }
    Card {
        Layout.fillWidth: true
        Layout.fillHeight: true
        Layout.minimumHeight: Tokens.bar
        Layout.preferredHeight: Math.min(list.contentHeight, 3 * Tokens.bar)
        Layout.maximumHeight: Layout.preferredHeight

        ListView {
            id: list

            anchors.fill: parent
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            model: root.problems

            ScrollBar.vertical: ScrollBar {}
            delegate: RowLayout {
                id: entry

                required property var modelData

                width: ListView.view.width
                height: Tokens.bar
                spacing: Tokens.space3

                Glyph {
                    Layout.leftMargin: Tokens.space4
                    glyph: "warning"
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.rightMargin: Tokens.space4
                    spacing: 0

                    Label {
                        Layout.fillWidth: true
                        text: entry.modelData.name
                        textFormat: Text.PlainText
                        elide: Text.ElideMiddle
                    }
                    Label {
                        Layout.fillWidth: true
                        text: Words.problem(entry.modelData.problem, entry.modelData.detail)
                        textFormat: Text.PlainText
                        opacity: Tokens.quiet
                        elide: Text.ElideRight
                    }
                }
            }
        }
    }
}
