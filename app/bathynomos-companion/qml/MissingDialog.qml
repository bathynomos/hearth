pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import BathynomOS.Companion

// Asks for the files that extensions need before the work can start.
Dialog {
    id: root

    required property Preparation preparation

    readonly property var missing: preparation.missing
    readonly property bool settled: missing.every(it => it.file)

    anchors.centerIn: Overlay.overlay
    width: Math.min(Tokens.column, Overlay.overlay?.width ?? 0)
    modal: true
    closePolicy: Popup.CloseOnEscape
    title: Words.missingTitle
    // The games that wait for a file are told once the work has asked for it.
    onMissingChanged: {
        if (missing.length > 0)
            open();
        else
            close();
    }
    onAccepted: preparation.prepare()

    ColumnLayout {
        width: parent.width
        spacing: Tokens.space3

        Label {
            Layout.fillWidth: true
            text: Words.missingText
            wrapMode: Text.Wrap
        }
        Repeater {
            model: root.missing
            delegate: Card {
                id: asked

                required property var modelData
                required property int index

                Layout.fillWidth: true
                implicitHeight: row.implicitHeight

                SettingRow {
                    id: row

                    width: parent.width
                    glyph: asked.modelData.file ? "done" : "files"
                    title: asked.modelData.label
                    text: asked.modelData.file || Words.neededBy(asked.modelData.plugin, asked.modelData.games)

                    ActionButton {
                        text: Words.choose
                        glyph: "folder"
                        onClicked: {
                            file.place = asked.index;
                            file.open();
                        }
                    }
                }
            }
        }
    }
    footer: DialogButtonBox {
        ActionButton {
            text: Words.cancel
            DialogButtonBox.buttonRole: DialogButtonBox.RejectRole
        }
        ActionButton {
            text: Words.prepareWithoutThem
            visible: !root.settled
            DialogButtonBox.buttonRole: DialogButtonBox.ActionRole
            onClicked: root.preparation.prepareOthers()
        }
        ActionButton {
            text: Words.continues
            highlighted: true
            enabled: root.settled
            DialogButtonBox.buttonRole: DialogButtonBox.AcceptRole
        }
    }
    FileDialog {
        id: file

        property int place

        title: Words.chooseFiles
        onAccepted: root.preparation.give(place, selectedFile)
    }
}
