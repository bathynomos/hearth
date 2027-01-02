import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Settings > System > Prepare another console: the console, the card or the drive that
// installs BathynomOS on it, then the writing.
StageTemplate {
    id: root

    // Whether what has the focus is drawn focused.
    required property bool showsFocus

    readonly property int place: shell.otherConsoleStep
    readonly property bool isCard: shell.otherConsole.isCard ?? true
    readonly property bool needsHekate: shell.otherConsole.needsHekate ?? false
    readonly property bool lacksHekate: shell.otherConsole.lacksHekate ?? false
    readonly property string consoleName: nameOf(shell.otherConsole.name ?? "")
    readonly property bool choosesCard: place === Shell.ChoosingCard && shell.cards.length > 0
    readonly property int focusIndex: showsFocus ? shell.settingsPageFocus : -1
    readonly property var hints: {
        const back = {
            button: HintBar.Back,
            label: qsTr("Back")
        };
        const index = shell.settingsPageFocus;
        let label = action;
        if (place === Shell.ChoosingConsole)
            label = qsTr("Choose");
        else if (choosesCard)
            label = shell.cards[index]?.tooSmall ? "" : qsTr("Choose");
        else if (place === Shell.CardIsReady)
            label = readyLabels[index] ?? "";
        return label === "" ? [back] : [back,
            {
                button: HintBar.Accept,
                label: label
            }
        ];
    }
    //: The last button of a sequence of screens, which has nothing more to do.
    readonly property var readyLabels: [qsTr("Done"),
        //: A button: prepares another console, or another card for the same one.
        qsTr("Prepare another one")]

    function nameOf(name: string): string {
        //: Any computer, among the consoles to install BathynomOS on.
        return name || qsTr("PC");
    }

    function mediumOf(isCard: bool): string {
        return isCard ? qsTr("microSD card") : qsTr("USB drive");
    }

    step: {
        switch (place) {
        case Shell.ChoosingConsole:
            return 1;
        case Shell.ChoosingCard:
            return 2;
        case Shell.WritingCard:
        case Shell.CardIsReady:
            return 3;
        default:
            return 0;
        }
    }
    icon: {
        switch (place) {
        case Shell.NoRelease:
            return "network";
        case Shell.ChoosingCard:
            if (lacksHekate)
                return "network";
            return choosesCard ? "" : "hard-drive";
        case Shell.CardFailed:
            return "warning-circle";
        default:
            return "";
        }
    }
    title: {
        switch (place) {
        case Shell.ChoosingCard:
            return consoleName;
        case Shell.WritingCard:
            return isCard ? qsTr("Preparing the card") : qsTr("Preparing the drive");
        case Shell.CardIsReady:
            return isCard ? qsTr("The card is ready") : qsTr("The drive is ready");
        case Shell.CardFailed:
            return isCard ? qsTr("The card couldn't be prepared") : qsTr("The drive couldn't be prepared");
        default:
            return Strings.otherConsole;
        }
    }
    body: {
        switch (place) {
        case Shell.NoRelease:
            return qsTr("Connect the console in Settings\u00a0›\u00a0Network, or plug in a USB drive that holds the files of a version of BathynomOS.");
        case Shell.ChoosingConsole:
            return qsTr("Choose the console to install BathynomOS on.");
        case Shell.ChoosingCard:
            {
                if (lacksHekate)
                    //: hekate is the name of a program, which a Nintendo Switch starts BathynomOS with.
                    return qsTr("A Switch also needs hekate, which the USB drive doesn't hold. Connect the console in Settings\u00a0›\u00a0Network to download it, or copy its archive to the drive, next to the files of BathynomOS.");
                const size = Strings.size(shell.otherConsole.minSize ?? 0);
                if (!choosesCard)
                    return (isCard ?
                        //: %1 is a size, such as "30 GB".
                        qsTr("Insert a microSD card of at least %1 in this console.") :
                        //: %1 is a size, such as "30 GB".
                        qsTr("Plug in a USB drive of at least %1.")).arg(size);
                const choice = (isCard ?
                    //: %1 is a size, such as "30 GB".
                    qsTr("Choose the microSD card to prepare, of at least %1. Everything on it will be erased.") :
                    //: %1 is a size, such as "30 GB".
                    qsTr("Choose the USB drive to prepare, of at least %1. Everything on it will be erased.")).arg(size);
                const version = (shell.otherConsoleOnline ?
                    //: %1 is the version of BathynomOS that the other console gets.
                    qsTr("Version %1 will be downloaded.") :
                    //: %1 is the version of BathynomOS that the other console gets.
                    qsTr("Version %1 will be copied from the USB drive that holds it.")).arg(shell.otherConsoleVersion);
                if (!needsHekate)
                    return `${choice}\n\n${version}`;
                //: hekate is the name of a program, and CTCaer that of its author.
                const hekate = qsTr("The card will also hold hekate from CTCaer, which starts BathynomOS on a Switch.");
                return `${choice}\n\n${version} ${hekate}`;
            }
        case Shell.WritingCard:
            if (isCard)
                return shell.otherConsoleOnline ? qsTr("Leave the card in and keep the console connected to the network. You can play in the meantime.") : qsTr("Leave the card and the USB drive in. You can play in the meantime.");
            return shell.otherConsoleOnline ? qsTr("Leave the drive in and keep the console connected to the network. You can play in the meantime.") : qsTr("Leave both drives in. You can play in the meantime.");
        case Shell.CardIsReady:
            if (!isCard)
                return qsTr("Take it out, plug it into the other PC, then start that PC from it.");
            if (needsHekate)
                //: hekate is the name of a program, which the player starts on a Nintendo Switch.
                return qsTr("Take it out and put it in the Switch, then start hekate as you usually do. BathynomOS starts by itself after it.");
            //: %1 is the name of a console, such as "Anbernic RG35XX H".
            return qsTr("Take it out and put it in the %1, then turn that console on. If its screen stays dark, prepare the card again for the same model with its other screen, if the list has one.").arg(consoleName);
        case Shell.CardFailed:
            if (needsHekate && shell.otherConsole.untouched)
                //: hekate is the name of a program, which a Nintendo Switch starts BathynomOS with.
                return qsTr("hekate couldn't be downloaded, so the card was left as it was. Check the network, then try again.");
            return shell.otherConsoleOnline ? qsTr("The download or the writing stopped. Check the network, then try again. If it stops again, use another card or drive.") : qsTr("The copy or the writing stopped. If it stops again, use another card or drive.");
        default:
            return "";
        }
    }
    action: {
        switch (place) {
        case Shell.NoRelease:
            return shell.settingsPageFocus === 0 ? qsTr("Try again") : "";
        case Shell.CardFailed:
            return qsTr("Try again");
        default:
            return "";
        }
    }
    actionFocused: focusIndex === 0

    Row {
        x: root.metrics.stageControlInset
        y: root.metrics.stageControlY(parent.height, height)
        visible: root.place === Shell.LookingForRelease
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
            text: qsTr("Looking for the latest version…")
        }
    }

    ChoiceList {
        y: root.metrics.stageControlY(parent.height, height)
        width: parent.width
        maxHeight: parent.height
        visible: root.place === Shell.ChoosingConsole
        metrics: root.metrics
        showsFocus: root.showsFocus
        focusIndex: visible ? root.shell.settingsPageFocus : -1
        rows: visible ? root.shell.consoleRows.map(row => ({
                    icon: row.nested ? "" : row.name === "" ? "monitor" : "game-controller",
                    text: root.nameOf(row.name),
                    //: Under the model of a console that its maker also sold with another screen later.
                    detail: row.laterScreen ? qsTr("With its later screen") : "",
                    value: row.models > 0 ? qsTr("%Ln models", "", row.models) : root.mediumOf(row.isCard),
                    folds: row.models > 0,
                    unfolded: row.unfolded,
                    nested: row.nested
                })) : []
    }

    ChoiceList {
        y: root.metrics.stageControlY(parent.height, height)
        width: parent.width
        maxHeight: parent.height
        visible: root.choosesCard
        metrics: root.metrics
        showsFocus: root.showsFocus
        focusIndex: visible ? root.shell.settingsPageFocus : -1
        rows: visible ? root.shell.cards.map(card => ({
                    icon: "hard-drive",
                    text: Strings.driveName(card),
                    //: Of a memory card or a drive.
                    detail: card.tooSmall ? qsTr("Too small") : "",
                    value: Strings.size(card.size),
                    held: card.tooSmall
                })) : []
    }

    Column {
        x: root.metrics.stageControlInset
        y: root.metrics.stageControlY(parent.height, height)
        width: parent.width - 2 * x
        spacing: root.metrics.space3

        ProgressBar {
            width: parent.width
            visible: root.place === Shell.WritingCard
            metrics: root.metrics
            share: root.shell.otherConsolePercent / 100
        }

        UiText {
            visible: root.place === Shell.WritingCard
            metrics: root.metrics
            textStyle: UiText.Label
            color: Tokens.textSecondary
            font.features: {
                "tnum": 1
            }
            text: Strings.percent(root.shell.otherConsolePercent)
        }

        ButtonStack {
            width: parent.width
            visible: root.place === Shell.CardIsReady
            metrics: root.metrics
            labels: visible ? root.readyLabels : []
            focusIndex: root.focusIndex
        }
    }
}
