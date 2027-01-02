pragma ComponentBehavior: Bound

import QtQuick
import BathynomOS.Design
import BathynomOS.Media

// Multimedia, over the whole of its window: the home, the page of a medium and that of a
// title, which are all made beforehand and keep their place.
Item {
    id: root

    required property MediaSpace space
    required property Metrics metrics

    readonly property bool upright: height > width
    readonly property Page page: [home, medium, title, book, sound, film, search, list][space.shown]
    // What is heard goes on under the other pages.
    readonly property bool heard: space.sound.name !== undefined && page !== sound && page !== film
    readonly property var names: [qsTr("Films"), qsTr("Series"), qsTr("Music"), qsTr("Podcasts"), qsTr("Books and comics")]
    readonly property var icons: ["film-strip", "monitor-play", "music-notes", "microphone", "book-open"]
    // Of their covers.
    readonly property var shapes: [2 / 3, 2 / 3, 1, 1, 0.71]
    // Of the picture of an episode.
    readonly property real sceneShape: 16 / 9

    // The section of a page that is about this, and an empty one where there is none.
    function section(sections, heading) {
        return sections.find(section => section.heading === heading) ?? {
            entries: []
        };
    }

    // They are named with what they are parts of, unless `within` it. The songs of an album
    // have its cover.
    function shaped(entries, within = false) {
        return Array.from(entries, entry => Object.assign({
                shape: within && entry.episode !== undefined ? sceneShape : shapes[entry.medium]
            }, entry, {
                facts: Words.facts(entry),
                name: within ? Words.name(entry) : Words.full(entry),
                value: Words.time(entry.length),
                by: within && entry.published !== undefined ? Words.date(entry.published) : entry.by,
                cover: within && entry.medium === MediaSpace.Music ? "" : entry.cover
            }));
    }

    function heading(section): string {
        switch (section.heading) {
        case MediaSpace.Resumed:
            return qsTr("Continue");
        case MediaSpace.Next:
            return qsTr("Up next");
        case MediaSpace.New:
            return qsTr("New");
        case MediaSpace.All:
            return [qsTr("All films"), qsTr("All series"), qsTr("All the music"), qsTr("All podcasts"), qsTr("All books and comics")][space.openMedium];
        case MediaSpace.Season:
            return Words.season(section);
        default:
            return "";
        }
    }

    // What ActionRow takes.
    function act(entry) {
        switch (entry.action) {
        case MediaSpace.Find:
            return {
                icon: "plus",
                text: qsTr("Add a podcast")
            };
        case MediaSpace.Follow:
            return {
                icon: "plus",
                //: A button: to have the new episodes of a podcast.
                text: qsTr("Follow")
            };
        case MediaSpace.Unfollow:
            return {
                icon: "x",
                //: A button: to have the new episodes of a podcast no more.
                text: qsTr("Stop following")
            };
        case MediaSpace.AddServer:
            return {
                icon: "plus",
                text: qsTr("Add a server")
            };
        case MediaSpace.SignIn:
            return {
                icon: "user",
                text: qsTr("Sign in again")
            };
        case MediaSpace.RemoveServer:
            return {
                icon: "trash",
                text: qsTr("Remove this server")
            };
        default:
            return {
                icon: space.about.medium === MediaSpace.Books && !space.about.isHeard ? "book-open" : "play",
                text: space.about.isUnderWay ? qsTr("Continue") : verb(space.about)
            };
        }
    }

    // What SectionList takes.
    function listed(sections, kindOf) {
        return Array.from(sections, section => ({
                    heading: heading(section),
                    kind: kindOf(section),
                    shape: shapes[section.entries[0].medium],
                    entries: section.heading === MediaSpace.Actions ? Array.from(section.entries, act) : shaped(section.entries, [MediaSpace.Parts, MediaSpace.Season].includes(section.heading))
                }));
    }

    function verb(about): string {
        switch (about.medium) {
        case MediaSpace.Music:
        case MediaSpace.Podcasts:
            return qsTr("Listen");
        case MediaSpace.Books:
            return about.isHeard ? qsTr("Listen") : qsTr("Read");
        default:
            return qsTr("Play");
        }
    }

    component Page: Item {
        // What the main button does here.
        property string accept: qsTr("Open")
        property string back: qsTr("Back")

        anchors.fill: parent
        visible: root.page === this
    }

    Rectangle {
        anchors.fill: parent
        color: Tokens.bgBase
    }

    Page {
        id: home

        readonly property var sections: Array.from(root.space.home)
        readonly property var started: root.section(sections, MediaSpace.Resumed).entries
        readonly property var fresh: root.section(sections, MediaSpace.New).entries
        readonly property var ways: root.section(sections, MediaSpace.Media).entries
        readonly property int focused: sections[root.space.homeFocus.x]?.heading ?? -1

        // The place of a line of the page among the sections, where an empty one is not.
        function place(line: int): int {
            const heading = [MediaSpace.Resumed, MediaSpace.New, MediaSpace.Media][line];
            return sections.findIndex(section => section.heading === heading);
        }

        accept: focused === MediaSpace.Resumed ? qsTr("Continue") : qsTr("Open")

        HomePage {
            anchors.fill: parent
            metrics: root.metrics
            started: root.shaped(home.started)
            fresh: root.shaped(home.fresh)
            media: Array.from(home.ways, way => ({
                        name: root.names[way.medium] ?? qsTr("Servers"),
                        icon: root.icons[way.medium] ?? "network",
                        covers: way.covers ?? []
                    }))
            focusLine: [MediaSpace.Resumed, MediaSpace.New, MediaSpace.Media].indexOf(home.focused)
            focusIndex: root.space.homeFocus.y
            onChosen: (line, index) => root.space.touch(home.place(line), index)
        }
    }

    Page {
        id: medium

        accept: {
            switch (root.space.medium[root.space.mediumFocus.x]?.heading) {
            case MediaSpace.Actions:
                return qsTr("Add a podcast");
            case MediaSpace.Resumed:
            case MediaSpace.Next:
                return qsTr("Continue");
            case MediaSpace.New:
                // Only podcasts have some, which are episodes.
                return qsTr("Listen");
            default:
                return qsTr("Open");
            }
        }

        MediumPage {
            id: entries

            anchors.fill: parent
            metrics: root.metrics
            sections: root.listed(root.space.medium, section => {
                switch (section.heading) {
                case MediaSpace.Actions:
                    return SectionList.Actions;
                case MediaSpace.All:
                    return SectionList.Grid;
                case MediaSpace.New:
                    return SectionList.Entries;
                default:
                    return SectionList.Tiles;
                }
            })
            focusSection: root.space.mediumFocus.x
            focusIndex: root.space.mediumFocus.y
            onChosen: (section, index) => root.space.touch(section, index)
        }

        Tabs {
            x: root.metrics.marginX
            y: root.metrics.tabBarTop
            width: parent.width - 2 * x
            metrics: root.metrics
            buttonLabels: root.space.buttonLabels
            labels: Array.from(root.space.media, medium => root.names[medium])
            current: Array.from(root.space.media).indexOf(root.space.openMedium)
            takesTouch: true
            onTapped: (finger, index) => root.space.goTo(root.space.media[index])
        }
    }

    Page {
        id: title

        readonly property var about: root.space.about
        readonly property var sections: Array.from(root.space.title)
        readonly property var actions: Array.from(sections[0]?.entries ?? [], root.act)
        readonly property bool acts: root.space.titleFocus.x <= 0

        // What is begun of what the title is made of.
        readonly property bool goesOn: (sections[root.space.titleFocus.x]?.entries[root.space.titleFocus.y]?.share ?? 0) > 0

        accept: acts ? (actions[Math.max(0, root.space.titleFocus.y)]?.text ?? "") : goesOn ? qsTr("Continue") : root.verb(about)

        TitlePage {
            anchors.fill: parent
            metrics: root.metrics
            name: Words.name(title.about)
            facts: title.about.isServer ? title.about.facts : Words.facts(title.about)
            summary: title.about.trouble !== undefined ? Words.serverTrouble(title.about.trouble) : title.about.summary ?? ""
            logo: title.about.logo ?? ""
            backdrop: title.about.backdrop ?? ""
            cover: title.about.cover ?? ""
            action: title.actions[0]?.text ?? ""
            icon: title.actions[0]?.icon ?? ""
            others: title.actions.slice(1)
            sections: root.listed(title.sections.slice(1), section => [MediaSpace.Music, MediaSpace.Podcasts].includes(title.about.medium) ? SectionList.Entries : SectionList.Tiles)
            focusSection: root.space.titleFocus.x - 1
            focusIndex: root.space.titleFocus.y
            onActed: index => root.space.touch(0, index)
            onChosen: (section, index) => root.space.touch(section + 1, index)
        }
    }

    Page {
        id: book

        accept: pages.accept
        back: pages.back

        BookView {
            id: pages

            anchors.fill: parent
            space: root.space
            metrics: root.metrics
        }
    }

    Page {
        id: sound

        accept: stage.accept
        back: stage.back

        SoundView {
            id: stage

            anchors.fill: parent
            space: root.space
            metrics: root.metrics
        }
    }

    Page {
        id: film

        accept: cinema.accept
        back: cinema.back

        FilmView {
            id: cinema

            anchors.fill: parent
            space: root.space
            metrics: root.metrics
        }
    }

    Page {
        id: search

        accept: typing.accept
        back: typing.back

        SearchPage {
            id: typing

            anchors.fill: parent
            space: root.space
            metrics: root.metrics
        }
    }

    Page {
        id: list

        readonly property var focused: root.space.listed[root.space.listedFocus.x]

        accept: focused?.heading === MediaSpace.Actions ? qsTr("Add a server") : root.space.listing === MediaSpace.FoundServers ? qsTr("Sign in") : qsTr("Open")

        MediumPage {
            id: results

            anchors.fill: parent
            metrics: root.metrics
            headHeight: root.metrics.contentTop
            sections: Array.from(root.space.listed, section => {
                if (section.heading === MediaSpace.Actions)
                    return {
                        heading: "",
                        kind: SectionList.Actions,
                        entries: Array.from(section.entries, root.act)
                    };
                if (root.space.listing === MediaSpace.FoundPodcasts)
                    return {
                        heading: "",
                        kind: SectionList.Grid,
                        shape: root.shapes[MediaSpace.Podcasts],
                        entries: root.shaped(section.entries)
                    };
                return {
                    heading: "",
                    kind: SectionList.Entries,
                    entries: Array.from(section.entries, server => ({
                                name: server.name,
                                by: server.trouble === undefined ? server.facts : Words.serverTrouble(server.trouble)
                            }))
                };
            })
            focusSection: root.space.listedFocus.x
            focusIndex: root.space.listedFocus.y
            onChosen: (section, index) => root.space.touch(section, index)
        }

        UiText {
            x: root.metrics.marginX
            y: root.metrics.marginTop
            width: parent.width - 2 * x
            metrics: root.metrics
            textStyle: UiText.Title
            elide: Text.ElideRight
            text: {
                switch (root.space.listing) {
                case MediaSpace.LinkedServers:
                    return qsTr("Servers");
                case MediaSpace.FoundServers:
                    //: %1 is the address of a machine, which has several servers.
                    return Words.filled(qsTr("Which one of %1?"), root.space.sought);
                default:
                    //: %1 is what the player looked for.
                    return Words.filled(qsTr("Podcasts for “%1”"), root.space.sought);
                }
            }
        }
    }

    PlayingBar {
        x: root.metrics.marginX
        y: parent.height - root.metrics.marginBottom - height
        width: Math.min(hints.x - x - root.metrics.space5, root.metrics.mediumTileWidth)
        visible: root.heard && root.page !== book && root.page !== search
        space: root.space
        metrics: root.metrics
    }

    Waiting {
        anchors.centerIn: parent
        metrics: root.metrics
        expected: root.space.opening || root.space.following || root.space.searching && root.page !== search
    }

    FrameAnimation {
        running: root.space.ticking
        onTriggered: root.space.tick()
    }

    Binding {
        target: root.space
        property: "columns"
        value: root.page === home ? (root.upright ? 2 : Math.max(1, home.ways.length)) : root.page === list ? results.columns : entries.columns
    }

    HintBar {
        id: hints

        visible: !notice.shown && !removal.shown && !(root.page === book && pages.bare || root.page === film && cinema.bare)
        anchors.right: parent.right
        anchors.rightMargin: root.metrics.marginX
        metrics: root.metrics
        buttonLabels: root.space.buttonLabels
        confirmsRight: root.space.confirmsRight
        takesTouch: true
        hints: [
            {
                button: HintBar.Action,
                label: root.page === sound ? stage.toggles : root.page === film ? cinema.toggles : qsTr("Now playing"),
                shown: root.page === sound || root.page === film && !root.space.film.failed || root.heard && root.page !== book && root.page !== search
            },
            {
                button: HintBar.Back,
                label: root.page.back,
                shown: true
            },
            {
                button: HintBar.Accept,
                label: root.page.accept,
                shown: root.page.accept !== "" && !(root.page === sound && stage.accept === stage.toggles || root.page === film && cinema.accept === cinema.toggles)
            }
        ].filter(hint => hint.shown)
        onBackTapped: root.space.goBack()
    }

    DialogLayer {
        id: removal

        metrics: root.metrics
        buttonLabels: root.space.buttonLabels
        confirmsRight: root.space.confirmsRight
        shown: root.space.removalFocus >= 0
        active: shown
        takesTouch: true
        hints: {
            const leave = {
                button: HintBar.Back,
                label: qsTr("Cancel")
            };
            // The main button does the same on Cancel.
            return root.space.removalFocus === 1 ? [leave,
                {
                    button: HintBar.Accept,
                    label: qsTr("Remove")
                }
            ] : [leave];
        }
        onBackTapped: root.space.answerRemoval(false)

        Column {
            width: parent.width
            spacing: root.metrics.space3

            UiText {
                width: parent.width
                metrics: root.metrics
                textStyle: UiText.Title
                wrapMode: Text.Wrap
                //: %1 is the name of a server.
                text: Words.filled(qsTr("Remove %1?"), Words.name(title.about))
            }

            UiText {
                width: parent.width
                metrics: root.metrics
                color: Tokens.textSecondary
                wrapMode: Text.Wrap
                text: qsTr("What it holds stays on the server. To have it here again, you will need to sign in.")
            }
        }

        DialogButtons {
            width: parent.width
            metrics: root.metrics
            labels: [qsTr("Cancel"), qsTr("Remove")]
            focusIndex: root.space.removalFocus
            takesTouch: true
            onTapped: index => root.space.answerRemoval(index === 1)
        }
    }

    DialogLayer {
        id: notice

        readonly property int trouble: root.space.trouble

        metrics: root.metrics
        buttonLabels: root.space.buttonLabels
        confirmsRight: root.space.confirmsRight
        shown: trouble !== MediaSpace.NoTrouble
        active: shown
        takesTouch: true
        hints: [
            {
                button: HintBar.Accept,
                label: qsTr("OK")
            }
        ]
        onTroubleChanged: {
            if (shown)
                why.trouble = trouble;
        }

        UiText {
            width: parent.width
            metrics: root.metrics
            textStyle: UiText.Title
            wrapMode: Text.Wrap
            text: {
                switch (why.trouble) {
                case MediaSpace.NotFollowed:
                    return qsTr("This podcast cannot be followed now");
                case MediaSpace.NotKept:
                    return qsTr("Your podcasts could not be saved");
                case MediaSpace.ServersNotKept:
                    return qsTr("Your servers could not be saved");
                default:
                    return qsTr("This book did not open");
                }
            }
        }

        UiText {
            id: why

            // Kept while the dialog leaves.
            property int trouble: MediaSpace.NoTrouble

            width: parent.width
            metrics: root.metrics
            textStyle: UiText.Body
            color: Tokens.textSecondary
            wrapMode: Text.Wrap
            text: {
                switch (trouble) {
                case MediaSpace.NotFollowed:
                    return qsTr("Its feed did not answer. Try again later.");
                case MediaSpace.NotKept:
                case MediaSpace.ServersNotKept:
                    return qsTr("There may be no room left on this device.");
                case MediaSpace.Damaged:
                    return qsTr("Its file is damaged, or is not a book.");
                case MediaSpace.Unsupported:
                    return qsTr("Its format cannot be read.");
                case MediaSpace.Refused:
                    return qsTr("Its server asks you to sign in again.");
                case MediaSpace.Unreachable:
                    return qsTr("Its server is not answering.");
                default:
                    return qsTr("Something went wrong. Try again in a moment.");
                }
            }
        }

        PillButton {
            anchors.horizontalCenter: parent.horizontalCenter
            metrics: root.metrics
            focused: true
            text: qsTr("OK")

            Tap {
                metrics: root.metrics
                onTapped: root.space.forgetTrouble()
            }
        }
    }
}
