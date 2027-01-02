pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// The page of the downloads: what comes to the console, what waits and what came,
// with the details of the focused one beside them. A narrow screen has the list
// alone, and under it what the focused one needs from the player.
Item {
    id: root

    required property ShellController shell
    required property Metrics metrics
    // Whether the focused element is drawn focused.
    required property bool showsFocus
    // Whether the screen has the focus, and its edges answer.
    property bool active: false

    readonly property var transfers: shell.transfers
    readonly property bool empty: transfers.length === 0
    readonly property var focused: transfers[shell.transferFocus]
    // Shown for an entry that left, until its row and its details go.
    readonly property var gone: ({
            title: "",
            games: 0,
            software: [],
            cover: "",
            origin: "",
            drive: "",
            fromDrive: false,
            hasOptions: false,
            moves: false,
            place: -1,
            state: Shell.TransferWaiting,
            group: Shell.NextGroup,
            copied: 0,
            total: 0,
            room: 0,
            free: -1,
            remaining: -1,
            speed: -1,
            finished: -1
        })
    readonly property real gap: metrics.space6
    readonly property real columnWidth: metrics.narrow ? width - 2 * metrics.marginX : (width - gap) / 2 - metrics.marginX

    readonly property var hints: {
        const hints = [
            {
                button: HintBar.Back,
                label: qsTr("Back")
            }
        ];
        if (focused !== undefined && focused.hasOptions)
            hints.unshift({
                button: HintBar.Menu,
                label: qsTr("Options")
            });
        const label = action();
        if (label !== "")
            hints.push({
                button: HintBar.Accept,
                label: label
            });
        return hints;
    }

    // What A does.
    function action(): string {
        if (empty)
            return qsTr("Open");
        if (focused === undefined)
            return "";
        if (focused.finished >= 0) {
            if (focused.finished === shell.suspendedGame)
                return qsTr("Resume");
            return shell.titleIsApp(focused.finished) ? qsTr("Open") : qsTr("Play");
        }
        if (shell.transferAction >= 0)
            return Strings.transferOption(shell.transferAction, focused);
        if (focused.hasOptions)
            return qsTr("Options");
        // Nothing can be done while a game that asks questions opens or is installed.
        return focused.state === Shell.TransferCopying ? qsTr("Choose") : "";
    }

    function header(group: int): string {
        switch (group) {
        case Shell.NeedsPlayerGroup:
            //: Over the downloads that failed or wait for the player.
            return qsTr("Needs you");
        case Shell.CurrentGroup:
            //: Over the downloads under way.
            return qsTr("In progress");
        case Shell.NextGroup:
            //: Over the downloads that wait for their turn.
            return qsTr("Up next");
        default:
            //: Over the downloads that ended.
            return qsTr("Finished");
        }
    }

    StageTemplate {
        id: stage

        anchors.fill: parent
        visible: root.empty
        shell: root.shell
        metrics: root.metrics
        active: root.active && root.empty
        icon: "download-simple"
        title: qsTr("No downloads")
        body: qsTr("The games you add show here, with their progress.")
        action: qsTr("Add games")
        actionFocused: root.showsFocus
    }

    StatusBar {
        visible: !root.empty
        shell: root.shell
        metrics: root.metrics

        UiText {
            id: title

            metrics: root.metrics
            textStyle: UiText.Title
            text: Strings.downloads
        }

        UiText {
            visible: root.shell.freeSpace >= 0
            anchors.baseline: title.baseline
            metrics: root.metrics
            textStyle: UiText.Label
            color: Tokens.textTertiary
            //: The free space on the console; %1 is a size, such as "212 GB".
            text: qsTr("%1 free").arg(Strings.size(root.shell.freeSpace))
        }
    }

    Item {
        // The rows go past the margins, for their text to be in line with the title.
        readonly property real inset: root.metrics.narrow ? root.metrics.rowPadding : root.metrics.space2

        visible: !root.empty
        x: root.metrics.marginX - inset
        y: root.metrics.contentTop
        width: root.columnWidth + (root.metrics.narrow ? 2 : 1) * inset
        height: (help.visible ? help.y - root.metrics.space3 : root.metrics.contentBottom) - y
        transform: Nudge {
            id: nudge

            metrics: root.metrics
        }

        RowList {
            id: list

            anchors.fill: parent
            metrics: root.metrics
            focusIndex: root.shell.transferFocus

            Repeater {
                model: root.transfers.length

                delegate: DownloadRow {
                    required property int index
                    readonly property bool first: index === 0 || root.transfers[index - 1]?.group !== transfer.group

                    y: list.places[index]?.top ?? 0
                    width: list.width
                    metrics: root.metrics
                    transfer: root.transfers[index] ?? root.gone
                    header: first ? root.header(transfer.group) : ""
                    gapAbove: first && index > 0 ? root.metrics.space4 : 0
                    focused: root.showsFocus && index === root.shell.transferFocus
                }
            }
        }

        ScrollIndicator {
            anchors.left: list.right
            anchors.leftMargin: root.metrics.narrow ? root.metrics.scrollIndicatorGap : root.metrics.space3
            height: list.height
            metrics: root.metrics
            total: list.contentHeight
            shown: list.height
            from: list.scroll
        }
    }

    UiText {
        id: help

        visible: root.metrics.narrow && text !== ""
        x: root.metrics.marginX
        y: root.metrics.contentBottom - height
        width: root.columnWidth
        metrics: root.metrics
        textStyle: UiText.Label
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: root.focused === undefined ? "" : Strings.transferHelp(root.focused)
    }

    Loader {
        active: root.focused !== undefined && !root.metrics.narrow
        x: root.width - root.metrics.marginX - width
        y: root.metrics.contentTop
        width: root.columnWidth - root.metrics.space3
        height: root.metrics.contentBottom - y
        sourceComponent: DownloadDetails {
            shell: root.shell
            metrics: root.metrics
            transfer: root.focused ?? root.gone
            speeds: root.shell.transferSpeeds
        }
    }

    Connections {
        target: root.shell
        enabled: root.active && !root.empty

        function onBoundaryReached(direction) {
            nudge.play(direction);
        }
    }
}
