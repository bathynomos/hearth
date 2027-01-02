import QtQuick
import BathynomOS.Design
import BathynomOS.Shell

// What a dialog waits for, beside a spinner.
Row {
    id: root

    required property Metrics metrics
    property alias text: label.text

    spacing: metrics.space3

    Spinner {
        id: spinner

        metrics: root.metrics
        anchors.verticalCenter: parent.verticalCenter
    }

    UiText {
        id: label

        width: root.width - spinner.width - root.spacing
        metrics: root.metrics
        textStyle: root.metrics.narrow ? UiText.Label : UiText.Body
        color: Tokens.textSecondary
        wrapMode: Text.Wrap
        anchors.verticalCenter: parent.verticalCenter
    }
}
