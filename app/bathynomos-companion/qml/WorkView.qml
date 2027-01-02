pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtQml.Models
import BathynomOS.Companion

// The work, with the game that is prepared and those after it.
ColumnLayout {
    id: root

    required property Preparation preparation

    spacing: 0

    component Steps: SortFilterProxyModel {
        id: steps

        required property int step

        model: root.preparation
        filters: ValueFilter {
            roleName: "step"
            value: steps.step
        }
    }

    ColumnLayout {
        Layout.fillWidth: true
        Layout.fillHeight: true
        Layout.margins: Tokens.space5
        spacing: Tokens.space4

        Label {
            text: Words.preparing
            font.pointSize: Application.font.pointSize * Tokens.title
            font.weight: Tokens.strong
        }
        Card {
            Layout.fillWidth: true
            implicitHeight: Tokens.picture + 2 * Tokens.space5

            Repeater {
                model: Steps {
                    step: Preparation.Current
                }
                delegate: RowLayout {
                    id: game

                    required property string title
                    required property url cover

                    anchors {
                        fill: parent
                        margins: Tokens.space5
                    }
                    spacing: Tokens.space4

                    CoverPicture {
                        Layout.preferredWidth: Tokens.picture
                        Layout.preferredHeight: Tokens.picture
                        cover: game.cover
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: Tokens.space1

                        Label {
                            Layout.fillWidth: true
                            text: game.title
                            textFormat: Text.PlainText
                            font.pointSize: Application.font.pointSize * Tokens.heading
                            font.weight: Tokens.strong
                            elide: Text.ElideRight
                        }
                        Label {
                            text: Words.place(root.preparation.place, root.preparation.chosen)
                            opacity: Tokens.quiet
                        }
                        ProgressBar {
                            Layout.fillWidth: true
                            Layout.topMargin: Tokens.space2
                            Layout.bottomMargin: Tokens.space2
                            value: root.preparation.share
                        }
                        RowLayout {
                            Label {
                                Layout.fillWidth: true
                                text: Words.done(root.preparation.share * root.preparation.size, root.preparation.size)
                                opacity: Tokens.quiet
                            }
                            Label {
                                text: Words.left(root.preparation.secondsLeft)
                                opacity: Tokens.quiet
                            }
                        }
                    }
                }
            }
        }
        Label {
            visible: next.count > 0
            text: Words.next
            font.weight: Tokens.strong
        }
        Card {
            Layout.fillWidth: true
            Layout.preferredHeight: next.contentHeight
            Layout.maximumHeight: next.contentHeight
            Layout.fillHeight: true
            visible: next.count > 0

            ListView {
                id: next

                anchors {
                    fill: parent
                    leftMargin: Tokens.space4
                    rightMargin: Tokens.space4
                }
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                model: Steps {
                    step: Preparation.Waiting
                }

                ScrollBar.vertical: ScrollBar {}
                delegate: GameRow {
                    width: ListView.view.width
                    height: Tokens.row
                }
            }
        }
        Item {
            Layout.fillHeight: true
        }
    }
    Rectangle {
        Layout.fillWidth: true
        Layout.preferredHeight: Tokens.bar
        color: Qt.alpha(Look.palette.windowText, Tokens.sunken)

        RowLayout {
            anchors {
                fill: parent
                leftMargin: Tokens.space5
                rightMargin: Tokens.space5
            }
            spacing: Tokens.space3

            Glyph {
                glyph: "drive"
            }
            Label {
                Layout.fillWidth: true
                text: root.preparation.drives[root.preparation.drive]?.name ?? ""
                textFormat: Text.PlainText
                elide: Text.ElideRight
            }
            ActionButton {
                text: Words.stop
                glyph: "stop"
                onClicked: root.preparation.stop()
            }
        }
    }
}
