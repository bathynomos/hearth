pragma Singleton

import QtQuick
import BathynomOS.Companion

// What the app says.
QtObject {
    readonly property string prepareGames: qsTr("Prepare games")
    readonly property string settings: qsTr("Settings")
    readonly property string dropGames: qsTr("Drop your games here")
    readonly property string whatItDoes: qsTr("They become files that your console recognises, with their title and cover. Your own files are never changed.")
    readonly property string looking: qsTr("Looking for games…")
    readonly property string chooseFolder: qsTr("Choose a folder")
    readonly property string chooseFiles: qsTr("Choose files")
    //: Before the buttons "Files" and "Folder".
    readonly property string add: qsTr("Add")
    readonly property string files: qsTr("Files")
    readonly property string folder: qsTr("Folder")
    readonly property string changeTitle: qsTr("Change the title")
    readonly property string chooseCover: qsTr("Choose the cover")
    //: Adds a translation of the game made by fans, from a file.
    readonly property string addTranslation: qsTr("Add a translation")
    readonly property string removeTranslation: qsTr("Remove the translation")
    //: Adds files to those that an extension turns into one game.
    readonly property string joinFiles: qsTr("Add files to this game")
    //: Above the names of the extensions that turn files into a game.
    readonly property string madeWith: qsTr("Made with")
    //: The kind of files to choose from.
    readonly property string pictures: qsTr("Pictures")
    //: The kind of files to choose from.
    readonly property string patches: qsTr("Translations")
    //: Before the name of a USB drive, a memory card or a folder.
    readonly property string writeTo: qsTr("Write to")
    readonly property string otherFolder: qsTr("Another folder…")
    readonly property string noDrive: qsTr("No USB drive or memory card")
    readonly property string tooBig: qsTr("Not enough space")
    readonly property string cancel: qsTr("Cancel")
    readonly property string save: qsTr("Save")
    readonly property string preparing: qsTr("Preparing games")
    //: Above the games that are prepared after this one.
    readonly property string next: qsTr("Next")
    readonly property string stop: qsTr("Stop")
    readonly property string plugItIn: qsTr("Plug it into your console, which will offer to add them.")
    readonly property string prepareOthers: qsTr("Prepare other games")

    readonly property string missingTitle: qsTr("A file is needed")
    readonly property string missingText: qsTr("It is asked for once, and stays on this computer.")
    readonly property string choose: qsTr("Choose")
    //: Starts the work without the games that need a file.
    readonly property string prepareWithoutThem: qsTr("Prepare the others")
    readonly property string continues: qsTr("Continue")

    readonly property string developer: qsTr("Developer")
    readonly property string developerMode: qsTr("Developer mode")
    readonly property string developerText: qsTr("Lets you add extensions, which turn other files into games")
    readonly property string addExtension: qsTr("Add an extension")
    readonly property string addExtensionText: qsTr("It acts with your rights on this computer. Add only those whose author you know.")
    readonly property string extensions: qsTr("Extensions")
    readonly property string adding: qsTr("Adding…")
    readonly property string remove: qsTr("Remove")
    readonly property string optional: qsTr("Optional")
    readonly property string needed: qsTr("Needed to prepare games")
    readonly property string removeText: qsTr("The files that you chose for it are forgotten, and stay where they are.")
    readonly property string useExtension: qsTr("Use this extension")
    readonly property string otherWindow: qsTr("The app is already open in another window. Change the settings there.")

    function neededBy(extension: string, games: int): string {
        //: %1 is the name of an extension.
        return qsTr("%1 needs it for %Ln games", "", games).arg(extension);
    }

    function version(version: string): string {
        //: %1 is the version of an extension: "Version 1.2".
        return qsTr("Version %1").arg(version);
    }

    function removeExtension(name: string): string {
        //: %1 is the name of an extension.
        return qsTr("Remove %1?").arg(name);
    }

    function ofFiles(files: int, bytes: real): string {
        //: %1 is the size of all the files: "3 files, 1.1 GB".
        return qsTr("%Ln files, %1", "", files).arg(size(bytes));
    }

    // Why an extension was not added; empty when it was.
    function refusal(refusal: int, detail: string): string {
        switch (refusal) {
        case Options.NotAPlugin:
            return qsTr("This file isn't an extension");
        case Options.Damaged:
            return qsTr("This extension is damaged");
        case Options.TooLarge:
            return qsTr("This extension is too large");
        case Options.Invalid:
            //: %1 is what is wrong, in English, for whoever wrote the extension.
            return qsTr("This extension can't be used: %1").arg(detail);
        case Options.NotKept:
            return qsTr("The extension couldn't be added. Check the space on this computer.");
        default:
            return "";
        }
    }

    function found(count: int): string {
        return qsTr("%Ln games found", "", count);
    }

    function notAdded(count: int): string {
        return qsTr("%Ln files not added", "", count);
    }

    function notPrepared(count: int): string {
        return qsTr("%Ln games not prepared", "", count);
    }

    // The button that starts the work.
    function prepare(count: int, bytes: real): string {
        //: %1 is the size of all the games: "Prepare 33 games, 41 GB".
        return qsTr("Prepare %Ln games, %1", "", count).arg(size(bytes));
    }

    function ready(count: int, name: string): string {
        if (count === 0)
            return qsTr("No game was prepared");
        //: %1 is the name of a USB drive, a memory card or a folder.
        return qsTr("%Ln games ready on “%1”", "", count).arg(name);
    }

    function place(place: int, count: int): string {
        //: "Game 5 of 33".
        return qsTr("Game %1 of %2").arg(place).arg(count);
    }

    function done(bytes: real, all: real): string {
        //: How much is done: "11 GB of 41 GB".
        return qsTr("%1 of %2").arg(size(bytes)).arg(size(all));
    }

    function left(seconds: int): string {
        if (seconds < 0)
            return "";
        if (seconds < 60)
            return qsTr("Less than a minute");
        const minutes = Math.round(seconds / 60);
        if (minutes < 60)
            return qsTr("About %Ln minutes", "", minutes);
        return qsTr("About %Ln hours", "", Math.round(minutes / 60));
    }

    function drive(drive: var): string {
        //: %1 is the name of a USB drive or a memory card, %2 a size: "GAMES, 58 GB free".
        return drive.free < 0 ? drive.name : qsTr("%1, %2 free").arg(drive.name).arg(size(drive.free));
    }

    function about(system: string, bytes: real): string {
        const name = Words.system(system);
        //: %1 is the name of a console, %2 a size: "GameCube, 1.1 GB".
        return name ? qsTr("%1, %2").arg(name).arg(size(bytes)) : size(bytes);
    }

    function size(bytes: real): string {
        const units = [
            //: A size in kilobytes, of 1000 bytes: "384 KB".
            qsTr("%1 KB"),
            //: A size in megabytes: "36 MB".
            qsTr("%1 MB"),
            //: A size in gigabytes: "1.4 GB".
            qsTr("%1 GB"),
            //: A size in terabytes: "1.8 TB".
            qsTr("%1 TB")
        ];
        let unit = 0;
        let value = Math.max(0.1, bytes / 1000);
        while (value >= 999.5 && unit < units.length - 1) {
            value /= 1000;
            unit += 1;
        }
        const decimals = value < 99.95 && Math.round(value * 10) % 10 !== 0 ? 1 : 0;
        return units[unit].arg(value.toLocaleString(Qt.locale(), "f", decimals));
    }

    // The product's own name, which some regions change; empty for a program made for the
    // console, which has none, and the id of one that an engine declares.
    function system(id: string): string {
        switch (id) {
        case "gba":
            return qsTr("Game Boy Advance");
        case "gb":
            return qsTr("Game Boy");
        case "gbc":
            return qsTr("Game Boy Color");
        case "nes":
            return qsTr("NES");
        case "snes":
            return qsTr("Super NES");
        case "md":
            return qsTr("Mega Drive");
        case "sms":
            return qsTr("Master System");
        case "gg":
            return qsTr("Game Gear");
        case "ps1":
            return qsTr("PlayStation");
        case "nds":
            return qsTr("Nintendo DS");
        case "3ds":
            return qsTr("Nintendo 3DS");
        case "psp":
            return qsTr("PlayStation Portable");
        case "gc":
            return qsTr("GameCube");
        case "wii":
            return qsTr("Wii");
        case "dc":
            return qsTr("Dreamcast");
        case "pc":
            return qsTr("PC");
        case "native":
            return "";
        default:
            return id;
        }
    }

    // `detail` is a sentence of an extension, or its name.
    function problem(problem: int, detail: string): string {
        switch (problem) {
        case Preparation.Damaged:
            return qsTr("This file is damaged or incomplete");
        case Preparation.Encrypted:
            return qsTr("This file is encrypted");
        case Preparation.Unknown:
            return qsTr("This format isn't recognised");
        case Preparation.Changed:
            return qsTr("The files of this game have changed since it was added");
        case Preparation.AlreadyThere:
            return qsTr("This game is already there");
        case Preparation.SameGame:
            return qsTr("This game is twice in the list");
        case Preparation.TooManyFiles:
            return qsTr("This game has too many files");
        case Preparation.NoTitle:
            return qsTr("This game needs a title");
        case Preparation.WrongPicture:
            return qsTr("This picture can't be used as a cover");
        case Preparation.WrongPatch:
            return qsTr("This translation is for another version of the game");
        case Preparation.OutputInGame:
            return qsTr("The games can't be written in a folder of this game");
        case Preparation.NoRoom:
            return qsTr("Not enough space");
        case Preparation.NotWritten:
            return qsTr("It couldn't be written");
        case Preparation.Said:
            return detail;
        case Preparation.PluginFailed:
            //: %1 is the name of an extension.
            return qsTr("%1 couldn't make a game of it").arg(detail);
        case Preparation.NotForThisComputer:
            //: %1 is the name of an extension.
            return qsTr("%1 doesn't work on this computer").arg(detail);
        case Preparation.Unfinished:
            //: %1 is the name of an extension.
            return qsTr("%1 needs another extension to finish").arg(detail);
        case Preparation.NotTogether:
            return qsTr("These files can't be made into one game");
        default:
            return qsTr("It couldn't be read");
        }
    }
}
