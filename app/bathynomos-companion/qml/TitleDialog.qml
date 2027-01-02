import QtQuick
import QtQuick.Controls
import BathynomOS.Companion

// Gives a game another title.
Dialog {
    id: root

    signal renamed(title: string)

    function show(title: string): void {
        field.text = title;
        open();
        field.selectAll();
        field.forceActiveFocus();
    }

    anchors.centerIn: Overlay.overlay
    modal: true
    title: Words.changeTitle
    onAccepted: renamed(field.text)

    TextField {
        id: field

        width: parent.width
        implicitWidth: Tokens.destination
        Accessible.name: Words.changeTitle
        onAccepted: root.accept()
    }
    footer: DialogButtonBox {
        ActionButton {
            text: Words.cancel
            DialogButtonBox.buttonRole: DialogButtonBox.RejectRole
        }
        ActionButton {
            text: Words.save
            highlighted: true
            DialogButtonBox.buttonRole: DialogButtonBox.AcceptRole
        }
    }
}
