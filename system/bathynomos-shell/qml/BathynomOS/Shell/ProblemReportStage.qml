import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Settings > System > Problem report: a code that a phone scans to take a file about what the
// console did.
StageTemplate {
    id: root

    // Whether the focused button is drawn focused.
    required property bool showsFocus

    readonly property int step: shell.logsStep
    readonly property var hints: {
        const back = {
            button: HintBar.Back,
            label: qsTr("Back")
        };
        return action === "" ? [back] : [back,
            {
                button: HintBar.Accept,
                label: action
            }
        ];
    }
    // The title, the sentence and the button of the page that the phone opens.
    readonly property var pageWords: [Strings.problemReport, qsTr("This file tells what the console did lately. Download it, then send it to whoever helps you."),
        //: A button of the page that the phone opens.
        qsTr("Download the file")]

    onPageWordsChanged: shell.setLogsWords(...pageWords)
    Component.onCompleted: shell.setLogsWords(...pageWords)

    icon: step === Shell.LogsWithoutNetwork ? "network" : step === Shell.LogsFailed ? "warning-circle" : ""
    title: {
        switch (step) {
        case Shell.LogsEnded:
            return qsTr("The code has expired");
        case Shell.LogsFailed:
            return qsTr("The file couldn't be prepared");
        default:
            return Strings.problemReport;
        }
    }
    body: {
        switch (step) {
        case Shell.LogsWithoutNetwork:
            return qsTr("Connect the console first: in Settings, choose Network. A code then shows here.");
        case Shell.LogsEnded:
            return qsTr("The file can no longer be downloaded with it.");
        case Shell.LogsFailed:
            return qsTr("Something went wrong on this console. Try again.");
        default:
            return qsTr("Scan the code with a phone that is on the same network as the console. It downloads a file about what the console did lately, and you choose who gets it.");
        }
    }
    action: {
        switch (step) {
        case Shell.LogsEnded:
            return qsTr("Show a new code");
        case Shell.LogsFailed:
            return qsTr("Try again");
        default:
            return "";
        }
    }
    actionFocused: showsFocus && shell.settingsPageFocus === 0

    Row {
        x: root.metrics.stageControlInset
        y: root.metrics.stageControlY(parent.height, height)
        visible: root.step === Shell.PreparingLogs
        spacing: root.metrics.iconGap

        Spinner {
            id: spinner

            metrics: root.metrics
            size: root.metrics.iconRow
            color: Tokens.textTertiary
        }

        UiText {
            // Its first line is level with the spinner.
            topPadding: (spinner.height - root.metrics.bodyLine) / 2
            metrics: root.metrics
            color: Tokens.textSecondary
            text: qsTr("Preparing the file…")
        }
    }

    QrCode {
        x: root.metrics.stageControlInset
        y: root.metrics.stageControlY(parent.height, height)
        visible: root.step === Shell.LogsCode
        room: Math.min(root.metrics.qrCode, parent.width - 2 * x, parent.height)
        text: root.shell.logsAddress
    }
}
