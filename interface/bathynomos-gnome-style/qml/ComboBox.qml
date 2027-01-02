import QtQuick
import QtQuick.Controls.impl
import QtQuick.Templates as T
import BathynomOS.Gnome

T.ComboBox {
    id: control

    implicitWidth: implicitContentWidth + leftPadding + rightPadding
    implicitHeight: Tokens.buttonHeight
    leftPadding: Tokens.margin
    rightPadding: implicitIndicatorWidth + 2 * Tokens.margin
    opacity: enabled ? 1 : Tokens.disabled
    font.weight: Tokens.strong

    delegate: ItemDelegate {
        required property var model
        required property int index

        width: ListView.view.width
        text: model[control.textRole] ?? ""
        highlighted: control.highlightedIndex === index
    }
    indicator: ColorImage {
        x: control.mirrored ? control.padding : control.width - width - Tokens.margin
        y: (control.height - height) / 2
        source: "qrc:/qt-project.org/imports/QtQuick/Controls/Basic/images/drop-indicator.png"
        color: Tokens.text
    }
    contentItem: Text {
        text: control.displayText
        font: control.font
        color: Tokens.text
        verticalAlignment: Text.AlignVCenter
        elide: Text.ElideRight
    }
    background: Rectangle {
        radius: Tokens.radius
        color: Tokens.fill(control, Tokens.filled)
        border.width: control.visualFocus ? Tokens.ring : 0
        border.color: Tokens.faded(Tokens.accent, Tokens.disabled)
    }
    popup: T.Popup {
        y: control.height + Tokens.spacing
        width: control.width
        height: contentItem.implicitHeight + topPadding + bottomPadding
        padding: Tokens.spacing

        contentItem: ListView {
            clip: true
            implicitHeight: contentHeight
            model: control.delegateModel
            currentIndex: control.highlightedIndex
        }
        background: Rectangle {
            radius: Tokens.dialogRadius
            color: Tokens.dialog
            border.width: Tokens.line
            border.color: Tokens.faded(Tokens.text, Tokens.trough)
        }
    }
}
