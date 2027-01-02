pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import BathynomOS.Companion

// The games found: which ones to prepare, what to change, and where to write them.
ColumnLayout {
    id: root

    required property Preparation preparation

    readonly property var drive: preparation.drives[preparation.drive] ?? null
    readonly property bool tooBig: drive !== null && drive.free >= 0 && preparation.size > drive.free

    signal folderAsked
    signal filesAsked

    spacing: 0

    RowLayout {
        Layout.fillWidth: true
        Layout.fillHeight: true
        spacing: 0

        ColumnLayout {
            Layout.margins: Tokens.space5
            Layout.bottomMargin: 0
            spacing: Tokens.space3

            RowLayout {
                spacing: Tokens.space2

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 0

                    Label {
                        Layout.fillWidth: true
                        text: Words.prepareGames
                        font.pointSize: Application.font.pointSize * Tokens.title
                        font.weight: Tokens.strong
                        elide: Text.ElideRight
                    }
                    Label {
                        text: root.preparation.looking ? Words.looking : Words.found(root.preparation.count)
                        opacity: Tokens.quiet
                    }
                }
                Label {
                    text: Words.add
                    opacity: Tokens.quiet
                }
                ActionButton {
                    text: Words.files
                    glyph: "files"
                    onClicked: root.filesAsked()
                }
                ActionButton {
                    text: Words.folder
                    glyph: "folder"
                    onClicked: root.folderAsked()
                }
            }
            ListView {
                id: list

                Layout.fillWidth: true
                Layout.fillHeight: true
                clip: true
                focus: true
                model: root.preparation
                boundsBehavior: Flickable.StopAtBounds

                ScrollBar.vertical: ScrollBar {}
                delegate: ItemDelegate {
                    id: game

                    required property int index
                    required property string title
                    required property string system
                    required property real size
                    required property url cover
                    required property bool chosen
                    required property string patch
                    required property var ways
                    required property int way
                    required property bool several
                    required property int files

                    width: ListView.view.width
                    height: Tokens.row
                    leftPadding: Tokens.space2
                    rightPadding: Tokens.space4
                    topPadding: 0
                    bottomPadding: 0
                    highlighted: ListView.isCurrentItem
                    Accessible.name: title
                    onClicked: {
                        list.currentIndex = index;
                        list.forceActiveFocus();
                    }

                    contentItem: RowLayout {
                        spacing: Tokens.space2
                        opacity: game.chosen ? 1 : Tokens.quiet

                        CheckBox {
                            checked: game.chosen
                            Accessible.name: game.title
                            onToggled: root.preparation.choose(game.index, checked)
                        }
                        GameRow {
                            Layout.fillWidth: true
                            title: game.title
                            system: game.system
                            size: game.size
                            cover: game.cover
                        }
                    }
                }
                Keys.onSpacePressed: {
                    const game = currentItem;
                    if (game)
                        root.preparation.choose(currentIndex, !game.chosen);
                }
            }
            ProblemList {
                Layout.fillWidth: true
                Layout.fillHeight: false
                Layout.bottomMargin: Tokens.space3
                problems: root.preparation.problems
                heading: Words.notAdded(root.preparation.problems.length)
            }
        }
        GamePane {
            Layout.fillHeight: true
            Layout.preferredWidth: Tokens.pane
            visible: list.currentItem !== null
            game: list.currentItem
            onTitleAsked: titleDialog.show(game.title)
            onCoverAsked: coverDialog.open()
            onPatchAsked: patchDialog.open()
            onPatchRemoved: root.preparation.patch(list.currentIndex, "")
            onFilesAsked: filesDialog.open()
            onWayChosen: way => root.preparation.chooseWay(list.currentIndex, way)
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
                text: Words.writeTo
                opacity: Tokens.quiet
            }
            ComboBox {
                id: destination

                // The last one names a folder.
                readonly property int other: root.preparation.drives.length

                function follow(): void {
                    currentIndex = Qt.binding(() => root.preparation.drive);
                }

                Layout.preferredWidth: Tokens.destination
                model: root.preparation.drives.map(drive => Words.drive(drive)).concat(Words.otherFolder)
                displayText: currentIndex < 0 ? Words.noDrive : currentText
                Component.onCompleted: follow()
                onModelChanged: follow()
                onActivated: index => {
                    if (index === other)
                        output.open();
                    else
                        root.preparation.chooseDrive(index);
                    follow();
                }
            }
            Label {
                Layout.fillWidth: true
                text: root.tooBig ? Words.tooBig : ""
                elide: Text.ElideRight
            }
            ActionButton {
                text: Words.prepare(root.preparation.chosen, root.preparation.size)
                glyph: "prepare"
                highlighted: true
                enabled: root.drive !== null && root.preparation.chosen > 0 && !root.tooBig && !root.preparation.looking
                onClicked: root.preparation.prepare()
            }
        }
    }
    FolderDialog {
        id: output

        title: Words.otherFolder
        onAccepted: root.preparation.chooseFolder(selectedFolder)
    }
    FileDialog {
        id: coverDialog

        title: Words.chooseCover
        nameFilters: [Words.pictures + " (*.png *.jpg *.jpeg)"]
        onAccepted: root.preparation.cover(list.currentIndex, selectedFile)
    }
    FileDialog {
        id: patchDialog

        title: Words.addTranslation
        nameFilters: [Words.patches + " (*.ips *.bps *.ups *.xdelta *.vcdiff)"]
        onAccepted: root.preparation.patch(list.currentIndex, selectedFile)
    }
    FileDialog {
        id: filesDialog

        title: Words.joinFiles
        fileMode: FileDialog.OpenFiles
        onAccepted: root.preparation.join(list.currentIndex, selectedFiles)
    }
    MissingDialog {
        preparation: root.preparation
    }
    TitleDialog {
        id: titleDialog

        onRenamed: title => root.preparation.rename(list.currentIndex, title)
    }
}
