pragma Singleton

import QtQml
import BathynomOS.Media

// The words for what the space tells of a title.
QtObject {
    // What a part is called among the others, which has a number, a name or both.
    function name(title: var): string {
        const place = numbered(title);
        if (place === "")
            return title?.name ?? "";
        //: %1 is "Volume 3", "Chapter 12" or "Episode 5", and %2 its own title.
        return title.name === "" ? place : filled(qsTr("%1: %2"), place, title.name);
    }

    // The same where there is little room.
    function shortly(title: var): string {
        return numbered(title) || (title?.name ?? "");
    }

    // A part away from what it is a part of.
    function full(title: var): string {
        if (title?.episode !== undefined)
            //: %1 is a series, and %2 "Season 1, episode 2".
            return filled(qsTr("%1 · %2"), title.by, placed(title));
        const place = shortly(title);
        if (!title?.by || place === title.by || numbered(title) === "")
            return place;
        //: %1 is a series of books, and %2 "Volume 3" or "Chapter 12".
        return filled(qsTr("%1 · %2"), title.by, place);
    }

    // A pattern with these in place of %1, %2 and so on. Unlike `arg`, it leaves a name that
    // has a "%2" in it as it is.
    function filled(pattern: string, ...parts): string {
        return pattern.replace(/%([1-9])/g, (_, place) => parts[place - 1]);
    }

    // Why a server does not let the player in, or is not found.
    function serverTrouble(trouble: int): string {
        switch (trouble) {
        case MediaSpace.NothingThere:
            return qsTr("No server that can be used here was found. Check the address.");
        case MediaSpace.Unreachable:
            return qsTr("It does not answer. Check that it is on, and on the same network.");
        case MediaSpace.Untrusted:
            return qsTr("Its certificate is not one that can be trusted.");
        case MediaSpace.Starting:
            return qsTr("It is not ready yet. Try again in a moment.");
        case MediaSpace.Refused:
            return qsTr("It does not accept this name or this password.");
        case MediaSpace.NoTokens:
            return qsTr("It does not let applications in with this account.");
        default:
            return qsTr("It failed. Try again later.");
        }
    }

    function numbered(title: var): string {
        if (title?.volume !== undefined)
            //: %1 is the number of a volume of comics.
            return qsTr("Volume %1").arg(title.volume);
        if (title?.chapter !== undefined)
            //: %1 is the number of a chapter of a manga.
            return qsTr("Chapter %1").arg(title.chapter);
        if (title?.episode !== undefined)
            //: %1 is the number of an episode in its season.
            return qsTr("Episode %1").arg(number(title.episode));
        return "";
    }

    // Where an episode is in its series.
    function placed(title: var): string {
        if (title.season === undefined)
            return numbered(title);
        //: The numbers of a season and of an episode of a series.
        return qsTr("Season %1, episode %2").arg(number(title.season)).arg(number(title.episode));
    }

    function season(section: var): string {
        if (section.season === undefined)
            //: The episodes of a series that are apart from its seasons.
            return qsTr("Specials");
        //: %1 is the number of a season of a series.
        return qsTr("Season %1").arg(number(section.season));
    }

    // What is told of a title under its name.
    function facts(title: var): string {
        const length = title?.medium === MediaSpace.Films && title.length > 0 ? minutes(Math.max(1, Math.round(title.length / 60))) : "";
        return [title?.facts, length].filter(fact => fact).join(" · ");
    }

    // How long it is, from a number of seconds; empty for none.
    function time(length: int): string {
        if (length <= 0)
            return "";
        const two = part => String(part).padStart(2, "0");
        const [hours, minutes, seconds] = [Math.floor(length / 3600), Math.floor(length / 60) % 60, length % 60];
        return hours > 0 ? `${hours}:${two(minutes)}:${two(seconds)}` : `${minutes}:${two(seconds)}`;
    }

    // The same of a place, which may be the start.
    function place(seconds: real): string {
        return time(seconds) || "0:00";
    }

    // The place of a film that is looked for.
    function moment(film: var): string {
        const time = place(Math.floor(Math.max(0, film?.target ?? 0)));
        //: %1 is a place in a film such as 1:02:45, and %2 the number of the scene that is there.
        return film?.scene === undefined ? time : qsTr("%1 · Scene %2").arg(time).arg(number(film.scene));
    }

    // From a number of milliseconds since 1970.
    function date(published: real): string {
        return new Date(published).toLocaleDateString(Qt.locale(), Locale.ShortFormat);
    }

    // How long something takes, from a number of minutes.
    function minutes(count: int): string {
        const [hours, minutes] = [Math.floor(count / 60), count % 60];
        if (hours === 0)
            //: A length of time, in minutes.
            return qsTr("%1 min").arg(number(minutes));
        if (minutes === 0)
            //: A length of time, in hours.
            return qsTr("%1 h").arg(number(hours));
        //: A length of time, in hours and minutes.
        return qsTr("%1 h %2 min").arg(number(hours)).arg(number(minutes));
    }

    // How fast a book is read aloud, 1 being as it was recorded.
    function speed(speed: real): string {
        //: %1 is a speed such as 1.25.
        return qsTr("%1×").arg(Number(speed).toLocaleString(Qt.locale(), "f", [1, 2, 4].findIndex(part => speed * part % 1 === 0)));
    }

    function number(number: int): string {
        return Number(number).toLocaleString(Qt.locale(), "f", 0);
    }

    // The same as `pages`, at the foot of a page.
    function numbers(first: int, last: int): string {
        //: The numbers of two pages of a book that are side by side.
        return last > first ? qsTr("%1 – %2").arg(number(first)).arg(number(last)) : number(first);
    }

    // The pages that are seen, from 1; `last` may be the first too.
    function pages(first: int, last: int): string {
        if (last > first)
            //: Two pages of a book that are side by side.
            return qsTr("Pages %1 and %2").arg(number(first)).arg(number(last));
        //: The number of a page of a book.
        return qsTr("Page %1").arg(number(first));
    }
}
