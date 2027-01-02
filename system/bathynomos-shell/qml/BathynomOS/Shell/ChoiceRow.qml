pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// A row of a list the player chooses from: a label, smaller under it what
// tells it from its like, and on the right a value and a check, if any. They go
// down to the second line when the label needs the room.
RowFrame {
    id: root

    // The player whose dot leads the row; 0 for none.
    property int player: 0
    // The file of the picture of an achievement, which leads its row; null for
    // another row.
    property var picture: null
    // Whether that achievement is locked.
    property bool locked: false
    property alias text: label.text
    property alias detail: detail.text
    // The file of the picture of the profile that the detail names; null without one.
    property var avatar: null
    property alias value: value.text
    property bool checked: false
    // Whether something about it is on its way.
    property bool busy: false
    property color checkColor: tint
    // Whether the row holds others, which show under it while it is `unfolded`.
    property bool folds: false
    property bool unfolded: false
    // Whether it is one of those, set in under the name of the row that holds it.
    property bool nested: false

    readonly property real room: width - contentX - metrics.rowPadding
    readonly property real besideTrailing: room - trailing.width - metrics.space3
    readonly property bool stacked: stacks(root.text, root.value, root.checked)

    // Whether this row would put `value` under the label `text`.
    function stacks(text: string, value: string, checked: bool): bool {
        // A call does not make a binding follow the font.
        void body.font;
        return value !== "" && body.advanceWidth(text) + metrics.space3 + body.advanceWidth(value) + (checked || folds ? trailing.spacing + metrics.chevronSize : 0) > room;
    }

    leadingWidth: {
        if (picture !== null)
            return metrics.rowArt;
        return player > 0 || nested || icon !== "" ? metrics.iconRow : 0;
    }
    textHeight: metrics.bodyLine + (root.detail !== "" || stacked ? metrics.captionLine : 0)

    FontMetrics {
        id: body

        font: label.font
    }

    Loader {
        x: root.metrics.rowPadding
        anchors.verticalCenter: parent.verticalCenter
        width: root.metrics.rowArt
        height: width
        active: root.picture !== null

        sourceComponent: AchievementPicture {
            metrics: root.metrics
            picture: root.picture
            locked: root.locked
        }
    }

    PlayerDot {
        visible: root.player > 0
        x: root.metrics.rowPadding + (root.leadingWidth - width) / 2
        anchors.verticalCenter: parent.verticalCenter
        metrics: root.metrics
        player: root.player
    }

    Item {
        x: root.contentX
        anchors.verticalCenter: parent.verticalCenter
        height: root.textHeight

        UiText {
            id: label

            width: root.stacked ? root.room : root.besideTrailing
            height: root.metrics.bodyLine
            metrics: root.metrics
            elide: Text.ElideRight
            color: root.tint
        }

        UiText {
            id: detail

            anchors.top: label.bottom
            visible: text !== ""
            x: portrait.visible ? portrait.width + root.metrics.space2 : 0
            width: root.besideTrailing - x
            height: root.metrics.captionLine
            metrics: root.metrics
            textStyle: UiText.Caption
            elide: Text.ElideRight
            color: Tokens.textSecondary
        }

        Avatar {
            id: portrait

            anchors.top: label.bottom
            visible: root.avatar !== null
            width: root.metrics.captionLine
            metrics: root.metrics
            picture: root.avatar ?? ""
        }
    }

    Row {
        id: trailing

        anchors.right: parent.right
        anchors.rightMargin: root.metrics.rowPadding
        anchors.verticalCenter: parent.verticalCenter
        anchors.verticalCenterOffset: root.stacked ? root.metrics.bodyLine / 2 : 0
        spacing: root.metrics.space2

        UiText {
            id: value

            anchors.verticalCenter: parent.verticalCenter
            metrics: root.metrics
            textStyle: root.stacked ? UiText.Caption : UiText.Body
            color: root.focused || root.held ? root.tint : Tokens.textSecondary
        }

        Loader {
            active: root.busy
            visible: active
            anchors.verticalCenter: parent.verticalCenter
            sourceComponent: Spinner {
                metrics: root.metrics
            }
        }

        Icon {
            visible: root.folds
            anchors.verticalCenter: parent.verticalCenter
            size: root.metrics.chevronSize
            name: "caret-right"
            color: value.color
            rotation: root.unfolded ? 90 : 0
        }

        Icon {
            visible: root.checked
            anchors.verticalCenter: parent.verticalCenter
            size: root.metrics.chevronSize
            name: "check"
            color: root.checkColor
        }
    }
}
