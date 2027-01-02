pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Those that the game in front can be played with, on other consoles, over quick access. It
// fills as they come.
DialogTemplate {
    id: root

    readonly property bool isEmpty: shell.partners.length === 0

    shown: shell.partnerFocus >= 0
    active: shown && !shell.systemLayerOpen
    hints: {
        const back = {
            button: HintBar.Back,
            label: qsTr("Back")
        };
        return isEmpty ? [back] : [back,
            {
                button: HintBar.Accept,
                label: qsTr("Choose")
            }
        ];
    }

    UiText {
        id: title

        width: parent.width
        metrics: root.metrics
        textStyle: UiText.Title
        wrapMode: Text.Wrap
        //: The title of the list of the players on other consoles.
        text: qsTr("Play with whom?")
    }

    UiText {
        visible: root.isEmpty
        width: parent.width
        metrics: root.metrics
        textStyle: UiText.Body
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: qsTr("Nobody is there for now. On another paired console, open a game that can play with this one.")
    }

    WaitingLine {
        visible: root.isEmpty
        width: parent.width
        metrics: root.metrics
        //: While the console looks for other players.
        text: qsTr("Searching…")
    }

    Item {
        readonly property real room: root.maxContentHeight - title.height - root.spacing
        readonly property real rowHeight: list.items[0]?.height ?? root.metrics.rowHeight

        visible: !root.isEmpty
        width: parent.width
        height: Math.min(list.contentHeight, Math.floor(room / rowHeight) * rowHeight)

        RowList {
            id: list

            anchors.fill: parent
            metrics: root.metrics
            focusIndex: root.shell.partnerFocus

            Repeater {
                model: root.shell.partners

                delegate: ChoiceRow {
                    required property int index
                    required property var modelData

                    y: list.places[index]?.top ?? 0
                    width: list.width
                    metrics: root.metrics
                    text: Strings.profileName(modelData.player)
                    //: %1 is the title of a game that someone plays, and %2 the name of their console.
                    detail: qsTr("%1 · %2").arg(modelData.game).arg(modelData.console)
                    avatar: root.shell.avatarSource(modelData.player.avatar)
                    focused: index === root.shell.partnerFocus && root.active
                }
            }
        }

        ScrollIndicator {
            anchors.left: parent.right
            anchors.leftMargin: root.metrics.space3
            height: parent.height
            metrics: root.metrics
            total: list.contentHeight
            shown: list.height
            from: list.scroll
        }
    }
}
