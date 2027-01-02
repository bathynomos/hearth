pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design

// T10 Browse. The home of multimedia: what is under way, what is new, and a way to the
// page of each medium. The program has its tabs over it, and its hints under it.
Item {
    id: root

    required property Metrics metrics
    // Those of TileRow; each may also have `facts`, a `logo` and a `backdrop`.
    required property list<var> started
    required property list<var> fresh
    // The `name` and the `icon` of each, and some `covers` of what the player has of it.
    required property list<var> media
    // The line that has the focus, of those of `HomePage.Line`, and its place there;
    // `focusIndex` is -1 under a finger.
    required property int focusLine
    required property int focusIndex
    // What the program has at the top and at the bottom.
    property real headHeight: metrics.contentTop
    property real footHeight: metrics.viewHeight - metrics.contentBottom

    enum Line {
        Started,
        Fresh,
        Media
    }

    readonly property bool upright: height > width
    // Under the last line, whose focus goes past it.
    readonly property real end: upright ? metrics.space4 : metrics.space3
    // The title that the words and the picture tell of, which stays while the focus is
    // on the media.
    property var told: started[0] ?? fresh[0] ?? null
    readonly property var aimed: focusIndex < 0 ? null : focusLine === HomePage.Started ? started[focusIndex] : focusLine === HomePage.Fresh ? fresh[focusIndex] : null

    // The title that is told may have changed, or be there no more.
    function tellAgain(): void {
        if (!aimed)
            told = started.concat(fresh).find(title => title.name === told?.name) ?? started[0] ?? fresh[0] ?? null;
    }

    // A finger touched a title or a medium.
    signal chosen(line: int, index: int)

    // A line that has the focus is whole on the screen, with the first under the head.
    function follow(): void {
        const line = [startedRow, freshRow, ways][focusLine];
        if (focusIndex < 0 || line === undefined)
            return;
        const top = lines.y + line.y;
        const last = Math.max(0, page.contentHeight - page.height);
        page.contentY = Math.min(last, Math.max(0, Math.min(page.contentY, top - headHeight), top + line.height + end - page.height));
    }

    onFocusLineChanged: follow()
    onFocusIndexChanged: follow()
    onStartedChanged: tellAgain()
    onFreshChanged: tellAgain()
    onAimedChanged: {
        if (aimed)
            told = aimed;
    }

    Artwork {
        anchors.fill: parent
        visible: !root.upright
        picture: root.told?.backdrop ?? ""
    }

    Flickable {
        id: page

        anchors.fill: parent
        anchors.bottomMargin: root.footHeight
        contentHeight: lines.y + lines.height + root.end
        boundsBehavior: Flickable.StopAtBounds
        interactive: contentHeight > height
        onContentHeightChanged: root.follow()
        onHeightChanged: root.follow()
        clip: interactive

        Behavior on contentY {
            enabled: !page.moving && !Motion.reduced

            NumberAnimation {
                duration: Tokens.durationSlow
                easing.type: Tokens.easingMove
            }
        }

        TitleWords {
            id: words

            x: root.metrics.marginX
            y: root.headHeight
            width: Math.min(root.width - 2 * x, root.metrics.readingWidth)
            visible: !root.upright && root.told !== null
            metrics: root.metrics
            name: root.told?.name ?? ""
            facts: root.told?.facts ?? ""
            logo: root.told?.logo ?? ""
        }

        Column {
            id: lines

            y: root.headHeight + (words.visible ? words.height + root.metrics.space3 : 0)
            width: root.width
            spacing: root.upright ? root.metrics.space6 : root.metrics.space3 + root.metrics.space1

            TileRow {
                id: startedRow

                width: root.width
                visible: root.started.length > 0
                metrics: root.metrics
                heading: qsTr("Continue")
                entries: root.started
                focusIndex: root.focusLine === HomePage.Started ? root.focusIndex : -1
                tileHeight: root.upright ? root.metrics.mediaTileLarge : root.metrics.mediaTile
                named: root.upright
                onChosen: index => root.chosen(HomePage.Started, index)
            }

            TileRow {
                id: freshRow

                width: root.width
                visible: root.fresh.length > 0
                metrics: root.metrics
                heading: qsTr("New")
                entries: root.fresh
                focusIndex: root.focusLine === HomePage.Fresh ? root.focusIndex : -1
                tileHeight: root.upright ? root.metrics.mediaTileMiddle : root.metrics.mediaTile
                named: root.upright
                onChosen: index => root.chosen(HomePage.Fresh, index)
            }

            Column {
                id: ways

                x: root.metrics.marginX
                width: root.width - 2 * x
                visible: root.media.length > 0
                spacing: root.metrics.wordsRoom(tiles.tileHeight)

                UiText {
                    width: parent.width
                    metrics: root.metrics
                    textStyle: UiText.Label
                    text: qsTr("Library")
                    elide: Text.ElideRight
                }

                Flow {
                    id: tiles

                    // All on one line, or two by two, the last one across when it is alone.
                    readonly property int columns: root.upright ? 2 : root.media.length
                    readonly property real tileHeight: root.upright ? root.metrics.mediaTile : root.metrics.mediumTile
                    readonly property real share: (width - (columns - 1) * spacing) / columns

                    width: parent.width
                    spacing: root.metrics.homeTileGap

                    Repeater {
                        model: root.media

                        MediumTile {
                            required property var modelData
                            required property int index

                            readonly property bool alone: root.upright && index === root.media.length - 1 && index % 2 === 0

                            width: Math.floor(alone ? tiles.width : root.upright ? tiles.share : Math.min(tiles.share, root.metrics.mediumTileWidth))
                            height: tiles.tileHeight
                            metrics: root.metrics
                            name: modelData.name
                            icon: modelData.icon
                            covers: modelData.covers ?? []
                            focused: root.focusLine === HomePage.Media && index === root.focusIndex
                            onChosen: root.chosen(HomePage.Media, index)
                        }
                    }
                }
            }
        }
    }
}
