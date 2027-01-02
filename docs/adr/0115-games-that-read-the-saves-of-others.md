# 0115: A game reads what the others of its console saved

Status: accepted (2027-01-02). Amends [0013](0013-game-saves.md) (each game saw its own saves alone) and [0022](0022-libretro-cores.md) (one more patch each for PPSSPP and Azahar)

## Context
A PSP keeps the saves of all its games on one memory stick, a Nintendo 3DS on one SD card, and games count on it: a sequel takes the hero of the game before, another gives something to who played its demo. BathynomOS gives each game a save directory of its own, so that a save is copied, sent, brought back and deleted with its game. A sequel found nothing there.

## Decision
**On a console that keeps the saves of all its games together, a game reads those of the others, and changes only its own.** The player has nothing to do: the sequel offers what it offered on the console.

- **The manifest of an engine says for which consoles**, by `shared` in `[saves.<system>]` ([engine-manifest.md](../../protocols/engine-manifest.md#saves)). An engine without it gets nothing of the other games, and a player engine cannot have it. It is a property of the console, never of a game: no list of sequels is kept.
- **What a game reads** is the saves of the same profile, for the games of the same system, by an engine of BathynomOS. A game that left the library is among them, since its saves stay. The saves of another profile never are: another player's memory stick is not in the console.
- **Read-only twice**: the unit binds the save directories of the other games read-only, and the engine shows them to the game as saves it cannot change.
- **A game that changes the save of another gets its own copy of it first**, whole on the disk before it takes its place. The first game keeps what it had.
- **On PSP, the game's own save wins** over one of the same name, then the save written last.
- **On Nintendo 3DS, what was changed last wins**, the game's own included. There a game has its save data, which no other game's replaces, and two kinds of data that several games may write: the extra data, which has a number and no owner, and the save data of another title, which a game opens by the number of that title. The console has one of each, and its games run one at a time, so each found what the last one left, a deletion included. A game takes a copy the first time it opens such data.
- **A count tells the last change, never a date.** A save that comes from another console has the date of its arrival ([0046](0046-saves-and-profiles-across-consoles.md)), and a deletion has none. The core keeps beside the data how many times games changed it, with a hash of what it held. It counts when the game ends, so that a game that saved nothing leaves its save as it was; data that differs from its record, after a crash, counts as changed once more. One that takes a copy takes the count with it. The record is part of the save, and travels with it.
- **A game that cannot take the data is refused it**, as a console that cannot read its card does: what it would write would be lost at its next start.
- **Another copy of the same game keeps its save data to itself.** On PSP the names of the saves of a game begin with a code, nearly always that of its disc, and a game never finds those that begin with the code of its own. Two copies of one game are two games in the library, and each continues where it was left.
- **What a game sees is settled as it starts**, or on Nintendo 3DS as it first opens the data: it does not see a game played meanwhile.

A cartridge or a memory card that the player inserts is another matter: it holds one game's save, which the other game may change, and the player chooses it.

## Alternatives rejected
- **One save directory for the console**: nothing would tell whose a save is, so none could be deleted, sent or brought back alone.
- **Copying the saves into each game's directory**: every game would hold every save, in several versions, and send them to the other consoles.
- **A question before the sequel starts, or an "Import" button**: the game already asks, in its own words.
- **A list of the sequels and what they read**: to be kept for ever, and wrong for what it misses.

## Consequences
- A game that lists every save of the memory stick, to copy or delete some, lists those of the other games. It cannot delete them. One that deletes its own copy of the save of another finds the original again.
- A sequel that takes the save of a game of one region refuses that of another, as on the console.
- As a game starts, the unit has one bind mount for each other game of the system that the profile played, and the engine lists their saves once. In play it costs a lookup by name: no process, no wake-up. The core of the Nintendo 3DS reads such data once in the directory of each other game that has it, as the game first opens it, then copies what it takes: as much reading as the data is large, within a loading of the game. It reads the game's own once more at its end, 64 KiB at a time.
- A Nintendo 3DS demo that would write straight into the save data of the full game is not heard: the game's own save data stays its own. Whether any does is not known.
- Going back to an earlier save of a Nintendo 3DS game does not take back what it shares, once another game has a later state of it.
- Two games that each had such data before this record keep their own, until one changes it: that one is then the last, and replaces the other's. The history of the saves ([0046](0046-saves-and-profiles-across-consoles.md)) has the state before.
- On two consoles that did not meet, the count compares how much each played, not when. With the same count, each game keeps its own until one changes it.
- After a crash of a game, another that has a copy of its save data may keep that copy until the first saves again.
- After going back to an earlier save of a game, a sequel that read the later one keeps what it read until the game saves again.
- A game played while the shell could not list the saves of the others, or with an older version of BathynomOS, does not see their changes, and they count over its own if they are more.
- What a Nintendo 3DS game writes elsewhere stays its own: files directly on the SD card, and what it keeps in the memory of the console. One that asks the console whether another title is installed hears that it is not.
- Two copies of one Nintendo 3DS game share their extra data, as on the console, and not their save data.

## What would change it
- A game that is confused by the saves of others, where the console showed it the same.
