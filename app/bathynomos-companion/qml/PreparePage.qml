import QtQuick
import QtQuick.Dialogs
import BathynomOS.Companion

// Games become what the console reads: the player adds them, checks them, and has them
// written.
Item {
    id: root

    required property var places

    Component.onCompleted: games.add(places)

    // Files dropped anywhere on the page are added.
    DropArea {
        id: drop

        anchors.fill: parent
        enabled: games.stage !== Preparation.Working
        onEntered: drag => drag.accepted = drag.hasUrls
        onDropped: event => games.add(event.urls)
    }
    Preparation {
        id: games
    }
    Timer {
        interval: Tokens.drivesEvery
        running: games.stage === Preparation.Listed
        repeat: true
        triggeredOnStart: true
        onTriggered: games.refreshDrives()
    }
    FolderDialog {
        id: folder

        title: Words.chooseFolder
        onAccepted: games.add([selectedFolder])
    }
    FileDialog {
        id: files

        title: Words.chooseFiles
        fileMode: FileDialog.OpenFiles
        onAccepted: games.add(selectedFiles)
    }
    EmptyView {
        anchors.fill: parent
        visible: games.stage === Preparation.Empty
        looking: games.looking
        problems: games.problems
        dropping: drop.containsDrag
        onFolderAsked: folder.open()
        onFilesAsked: files.open()
    }
    GamesView {
        anchors.fill: parent
        visible: games.stage === Preparation.Listed
        preparation: games
        onFolderAsked: folder.open()
        onFilesAsked: files.open()
    }
    WorkView {
        anchors.fill: parent
        visible: games.stage === Preparation.Working
        preparation: games
    }
    EndView {
        anchors.fill: parent
        visible: games.stage === Preparation.Ended
        preparation: games
    }
}
