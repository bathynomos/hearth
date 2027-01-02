import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Erasing a card or a drive to install another console with it, over the stage that prepares
// it.
QuestionDialog {
    id: root

    readonly property var card: shell.askedCard

    shown: shell.homeDialog === Shell.PrepareCardDialog
    focusIndex: shell.homeDialogFocus
    //: A button: erases a card or a drive, then writes BathynomOS on it for another console.
    confirmation: qsTr("Erase and prepare")

    DialogHeader {
        width: parent.width
        metrics: root.metrics
        //: %1 is the name of a memory card or of a drive, such as "SanDisk Extreme".
        title: qsTr("Erase %1?").arg(Strings.driveName(root.card))
        subtitle: Strings.size(root.card?.size ?? 0)
    }

    UiText {
        width: parent.width
        metrics: root.metrics
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: qsTr("Everything on it will be erased. It will then install BathynomOS on another console.")
    }
}
