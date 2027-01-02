pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import BathynomOS.Companion

// An extension, its options and the files that it asks for.
Card {
    id: root

    required property var modelData

    implicitHeight: rows.implicitHeight

    ColumnLayout {
        id: rows

        width: parent.width
        spacing: 0

        SettingRow {
            Layout.fillWidth: true
            glyph: "plugin"
            title: root.modelData.name
            text: root.modelData.runs ? Words.version(root.modelData.version) : Words.problem(Preparation.NotForThisComputer, root.modelData.name)

            Switch {
                checked: root.modelData.used
                enabled: root.modelData.runs
                Accessible.name: Words.useExtension
                onToggled: Options.usePlugin(root.modelData.id, checked)
            }
            ActionButton {
                text: Words.remove
                glyph: "remove"
                onClicked: removal.open()
            }
        }
        Repeater {
            model: root.modelData.files
            delegate: SettingRow {
                id: file

                required property var modelData

                Layout.fillWidth: true
                title: modelData.label
                text: modelData.file || (modelData.required ? Words.needed : Words.optional)

                ActionButton {
                    text: Words.choose
                    glyph: "folder"
                    onClicked: {
                        given.asked = file.modelData.id;
                        given.open();
                    }
                }
            }
        }
        Repeater {
            model: root.modelData.options
            delegate: SettingRow {
                id: option

                required property var modelData

                readonly property var value: modelData.value

                function choose(value: var): void {
                    Options.chooseOption(root.modelData.id, modelData.id, value);
                }

                Layout.fillWidth: true
                title: modelData.label

                Loader {
                    sourceComponent: typeof option.value === "boolean" ? onOrOff : option.modelData.choices.length > 0 ? choice : field
                }
                Component {
                    id: onOrOff

                    Switch {
                        checked: option.value
                        Accessible.name: option.title
                        onToggled: option.choose(checked)
                    }
                }
                Component {
                    id: choice

                    ComboBox {
                        model: option.modelData.labels
                        currentIndex: option.modelData.choices.indexOf(option.value)
                        Accessible.name: option.title
                        onActivated: index => option.choose(option.modelData.choices[index])
                    }
                }
                Component {
                    id: field

                    TextField {
                        readonly property bool numeric: typeof option.value === "number"

                        text: numeric ? Number(option.value).toLocaleString(Qt.locale(), "f", -128) : option.value
                        validator: numeric ? number : null
                        Accessible.name: option.title
                        onEditingFinished: option.choose(numeric ? Number.fromLocaleString(Qt.locale(), text) : text)

                        DoubleValidator {
                            id: number
                        }
                    }
                }
            }
        }
    }
    FileDialog {
        id: given

        property string asked

        title: Words.chooseFiles
        onAccepted: Options.giveFile(root.modelData.id, asked, selectedFile)
    }
    Dialog {
        id: removal

        anchors.centerIn: Overlay.overlay
        modal: true
        title: Words.removeExtension(root.modelData.name)
        onAccepted: Options.removePlugin(root.modelData.id)

        Label {
            width: parent.width
            text: Words.removeText
            wrapMode: Text.Wrap
        }
        footer: DialogButtonBox {
            ActionButton {
                text: Words.cancel
                DialogButtonBox.buttonRole: DialogButtonBox.RejectRole
            }
            ActionButton {
                text: Words.remove
                glyph: "remove"
                DialogButtonBox.buttonRole: DialogButtonBox.AcceptRole
            }
        }
    }
}
