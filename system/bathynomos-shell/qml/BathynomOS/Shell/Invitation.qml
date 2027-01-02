import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// Someone on another console can play with the player, or asks to: the game in front is paused
// until both players answered.
DialogTemplate {
    id: root

    readonly property var invitation: shell.invitation
    readonly property bool waits: invitation.waits ?? false
    readonly property string name: invitation.player === undefined ? "" : Strings.profileName(invitation.player)

    shown: shell.isInvited
    active: shown && shell.powerFocus < 0 && shell.criticalFocus < 0 && !shell.lostDialogOpen
    spacing: metrics.narrow ? metrics.space3 : metrics.space5
    hints: {
        const back = {
            button: HintBar.Back,
            label: buttons.labels[0]
        };
        // A on the first button reads the same as B.
        return invitation.focus === 1 ? [back,
            {
                button: HintBar.Accept,
                label: buttons.labels[1]
            }
        ] : [back];
    }

    DialogHeader {
        width: parent.width
        metrics: root.metrics
        title: root.waits
            //: The player waits for someone to play with: %1 is their name.
            ? qsTr("Play with %1").arg(root.name)
            //: The player is asked whether to play with someone: %1 is their name.
            : qsTr("Play with %1?").arg(root.name)
        subtitle: root.invitation.game ?? ""

        Avatar {
            width: root.metrics.dialogArt
            metrics: root.metrics
            picture: root.shell.avatarSource(root.invitation.player?.avatar ?? "")
        }
    }

    WaitingLine {
        visible: root.waits
        width: parent.width
        metrics: root.metrics
        //: %1 is the name of the player who is asked whether to play.
        text: qsTr("Waiting for an answer from %1…").arg(root.name)
    }

    UiText {
        visible: !root.waits
        width: parent.width
        metrics: root.metrics
        textStyle: root.metrics.narrow ? UiText.Label : UiText.Body
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        text: root.invitation.agrees
            //: %1 is the name of the player who asks to play together.
            ? qsTr("%1 wants to play with you.").arg(root.name)
            : qsTr("Both of your games are waiting for another player.")
    }

    DialogButtons {
        id: buttons

        width: parent.width
        metrics: root.metrics
        labels: root.waits ? [qsTr("Cancel")] : [qsTr("Not now"), Strings.playTogether]
        focusIndex: root.active ? root.invitation.focus ?? 0 : -1
    }
}
