import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import BathynomOS.Companion

// The only window.
ApplicationWindow {
    id: root

    required property string style
    // What to look for games in from the start.
    required property var places

    width: Tokens.windowWidth
    height: Tokens.windowHeight
    minimumWidth: Tokens.smallestWidth
    minimumHeight: Tokens.smallestHeight
    visible: true
    //: The name of the system, which its app for a computer has too.
    title: qsTr("BathynomOS")

    Binding {
        target: Look
        property: "style"
        value: root.style
    }
    Binding {
        target: Look
        property: "palette"
        value: root.palette
    }
    RowLayout {
        anchors.fill: parent
        spacing: 0

        Rectangle {
            Layout.fillHeight: true
            Layout.preferredWidth: Tokens.sidebar
            color: Qt.alpha(Look.palette.windowText, Tokens.sunken)

            ColumnLayout {
                anchors {
                    fill: parent
                    margins: Tokens.space2
                }
                spacing: Tokens.space1

                SidebarItem {
                    text: Words.prepareGames
                    glyph: "prepare"
                    page: preparePage
                }
                Item {
                    Layout.fillHeight: true
                }
                SidebarItem {
                    text: Words.settings
                    glyph: "settings"
                    page: settingsPage
                }
            }
        }
        StackLayout {
            id: pages

            Layout.fillWidth: true
            Layout.fillHeight: true

            PreparePage {
                id: preparePage

                places: root.places
            }
            SettingsPage {
                id: settingsPage
            }
        }
    }

    component SidebarItem: ItemDelegate {
        required property string glyph
        // That of `pages` which it shows.
        required property Item page

        Layout.fillWidth: true
        icon.source: Look.icon(glyph)
        icon.width: Tokens.glyph
        icon.height: Tokens.glyph
        spacing: Tokens.space3
        highlighted: pages.currentIndex === page.StackLayout.index
        onClicked: pages.currentIndex = page.StackLayout.index
    }
}
