pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Layouts
import BathynomOS.Companion

// The settings of the app, and the extensions that the player added.
ScrollView {
    id: root

    contentWidth: availableWidth
    // The files that extensions were given may have moved meanwhile.
    onVisibleChanged: {
        if (visible)
            Options.refreshPlugins();
    }

    ColumnLayout {
        width: root.availableWidth
        spacing: Tokens.space3

        Label {
            Layout.margins: Tokens.space5
            Layout.bottomMargin: 0
            text: Words.settings
            font.pointSize: Application.font.pointSize * Tokens.title
            font.weight: Tokens.strong
        }
        Label {
            Layout.fillWidth: true
            Layout.leftMargin: Tokens.space5
            Layout.rightMargin: Tokens.space5
            visible: !Options.available
            text: Words.otherWindow
            wrapMode: Text.Wrap
        }
        Heading {
            text: Words.developer
        }
        Card {
            Layout.fillWidth: true
            Layout.leftMargin: Tokens.space5
            Layout.rightMargin: Tokens.space5
            implicitHeight: developer.implicitHeight
            enabled: Options.available

            ColumnLayout {
                id: developer

                width: parent.width
                spacing: 0

                SettingRow {
                    Layout.fillWidth: true
                    glyph: "developer"
                    title: Words.developerMode
                    text: Words.developerText

                    Switch {
                        checked: Options.developer
                        Accessible.name: Words.developerMode
                        onToggled: Options.developer = checked
                    }
                }
                SettingRow {
                    Layout.fillWidth: true
                    visible: Options.developer
                    glyph: "files"
                    title: Words.addExtension
                    text: Words.addExtensionText

                    ActionButton {
                        text: Options.adding ? Words.adding : Words.choose
                        glyph: "folder"
                        enabled: !Options.adding
                        onClicked: archive.open()
                    }
                }
                SettingRow {
                    Layout.fillWidth: true
                    visible: Options.developer && title
                    glyph: "warning"
                    title: Words.refusal(Options.refusal, Options.detail)
                }
            }
        }
        Heading {
            visible: plugins.count > 0
            text: Words.extensions
        }
        Repeater {
            id: plugins

            model: Options.developer ? Options.plugins : []
            delegate: PluginCard {
                Layout.fillWidth: true
                Layout.leftMargin: Tokens.space5
                Layout.rightMargin: Tokens.space5
            }
        }
        Item {
            implicitHeight: Tokens.space5
        }
    }
    FileDialog {
        id: archive

        title: Words.addExtension
        nameFilters: [Words.extensions + " (*.bathynomos-plugin)"]
        onAccepted: Options.addPlugin(selectedFile)
    }

    component Heading: Label {
        Layout.leftMargin: Tokens.space5
        Layout.topMargin: Tokens.space3
        font.weight: Tokens.strong
    }
}
