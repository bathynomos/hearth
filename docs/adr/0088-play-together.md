# 0088: Play together: two games linked through a socket that the shell gives

Status: accepted (2027-01-02), built for the Game Boy and the Game Boy Color between two consoles; the other systems are to come. Amends [0022](0022-libretro-cores.md), which offered no link cable, [0029](0029-player-profiles.md) and [0011](0011-input-focus-in-the-compositor.md), for two games in front at once. Applies [0070](0070-one-home-of-paired-devices.md) and [0093](0093-the-protocol-between-devices.md).

## Context
Trades and battles are part of many games of handheld consoles. They need two games that exchange data while they run, by a cable or by the wireless of their console. The cores know how to do so in part, each in its own way: in one process, through libretro's packet interface, or with sockets of their own. Games have no network ([0020](0020-offline-first-and-player-engines.md)), and keep having none.

A player of such a console took a cable out of a bag and walked into the trade room. Nothing here may ask for more than that: no address, no port, no room to create, and no word about emulation.

## Decision

### Three pieces, each ignorant of the next
- **The core and its host** speak through libretro's packet interface (`RETRO_ENVIRONMENT_SET_NETPACKET_INTERFACE`). melonDS DS has most of it: it does not say its protocol, and waits for an answer without giving the time back, which a patch changes. The other cores get it by a patch, never an interface of BathynomOS's own. A core that opens sockets, as PPSSPP does, has its traffic put through it.
- **The host and the other side** share one local socket, which the shell gives with `Link()` of [`org.bathynomos.Game1`](../../protocols/dbus/org.bathynomos.Game1.xml). Whole packets cross it ([`game-link.md`](../../protocols/game-link.md)). The sandbox of a game does not change.
- **What is at the other end** is the host of another game on the same console, or the program that holds the connection to the other device ([0070](0070-one-home-of-paired-devices.md)). The host cannot tell.
- **Two games are linked when their engines say the same `LinkProtocol`.** The core names it, and changes it with what its packets mean, so two versions of BathynomOS can play together until then. Which games have something to say to each other is for the games: Red with Blue, or a game of one console with that of the next, as it was.
- **Consoles have numbers from the start.** Only two are linked today. The packets name who sends and who receives, so four on a cable or more by wireless need no other format.

### Between two consoles
The packets take a stream of the connection that paired consoles already have ([0093](0093-the-protocol-between-devices.md)), in `bathynomos-sync`, the one program that faces the network. The shell gives it the socket of the game, so no packet goes through the shell, and the games of a home or of a friend are told from strangers by the same keys as everything else. A console or a friend may ask for a link; the shell there gives a socket only for what its player agreed to. The packets go before the files of the same connection. A lost one is sent again and holds up those after it, also those that could be lost: a game that suffers from this is a reason to send these apart.

### One pause for both
HOME on one console pauses both games. The game that is left waiting would otherwise count the silence as a cable pulled out, in the middle of a trade. The host says that it is paused before `Pause()` returns, so before its unit is frozen. The other one stops its game, writes its save, and reports `held`, which the shell shows; it stays awake, unfrozen, for as long as it takes. Its player can go home or close the game meanwhile. The one that was paused and closes, or whose console is gone, ends the link, and the other game goes on alone.

### Time
- **Neither game blocks.** A core that waits for the other console returns from `retro_run` without a new frame. Its host stays awake, so sound, pause and close keep working.
- **Packets are read between two frames too**, as soon as they come: with one look a frame, each exchange would cost a frame on each side.
- **The two consoles run at their own pace**, and meet only when they exchange something. No state is rolled back or sent: what crosses is what crossed the cable, so a PC and an ARM handheld can be linked.

### Game Boy and Game Boy Color
The console that gives the clock sends each byte as its transfer starts, and stays there until the other one answers with its own. [The side that waits has no lower limit of speed](https://gbdev.io/pandocs/Serial_Data_Transfer_(Link_Cable).html), so the games see a cable, only slower. A game that is not ready for a byte first gets the time that the other console ran since the last one, four frames at most. The infrared port is not carried.

Measured on a PC (x86-64), two games written for it, two processes, each at 59.7 frames a second. Bytes exchanged a frame, by the delay each way:

| Delay | 0 | 1 ms | 2.5 ms | 20 ms |
|---|---|---|---|---|
| Bytes a frame | 14.4 | 4.7 | 2.7 | 0.4 |

No byte was lost or changed in any run, also when the consoles are half a frame apart, when a game is late, and when the link comes or goes in play. The longest call of `retro_run` took 6.6 ms, and none made its frame late. Cost on a machine with 1 GB: 92 KB in the core, whose picture is kept apart while a frame waits, and 64 KB in the host of a linked game. No game that was sold was run, nor an ARM machine, nor a real network.

### How two players find each other
- **A question, asked by the console**: when a game waits for a partner, and so does one of another paired console or a friend nearby with the same protocol, both players see one question, "Play with <player>?". Until both agree, nothing is linked. With nobody near, nothing is shown, and the game says that no one is there, as it always did.
- **A game waits when it sends to a console that is not there**, which its core gives to the host as any packet, without a link. `LinkState` then says `seeking`, until five seconds of play after the last one. A game that only listens is not seen: one of the two always speaks first, and the row below is for the others.
- **A row in the menu over the game** does the same when asked, for the games that the console cannot see wait.
- **Only the paired consoles and the friends of a console are offered**, and only they are told that a game waits.

The screens are in [experience.md](../design/experience.md#play-together).

**How two consoles agree.** The shells speak as peers, over the service `play-together` of the same connection. Each tells its open game (title, protocol, player, whether it waits for a partner) to the consoles that have one of the same protocol, and to all of them when its game starts to wait or its player opens the list. The player's yes or no goes to the console concerned alone. Each side remembers both answers, and once both are yes, the console with the lower key opens the link and is its number 0: no console decides for the other.

What a console tells another is how it stands with it, whole: its game, the yes of its player, and its no to the last yes of the other. Only the last one counts, and one at a time is on its way, so what is lost or crosses leads both to the same end, and a console that floods another gets one answer at a time. Each yes has a number of its own, drawn at random. A no names the yes that it refuses, and the link names both, so nothing late is taken for an answer to what came after. A console that hears nothing, or whose connection ends, counts as gone; each tells the other where it stands again as soon as they are connected.

### The order
1. Game Boy and Game Boy Color, two consoles.
2. **Two players on one console**, a game and a profile each. There is no delay, and every game works. Two games are then in front: each has its picture, its controllers and its profile. Nothing may take a game for having one controller or one profile of its own, since one player with two games, who passes the controller from one to the other, comes after.
3. Nintendo 3DS, over the network.
4. Game Boy Advance. Its cable exchanges several times a frame, and was made for that alone: it is for two games on one console, where nothing is late. Between two consoles, the Wireless Adapter, which the games expected to be slow.
5. PSP.
6. Nintendo DS. Its wireless gives an answer a few milliseconds at most: over a network cable, and not promised over Wi-Fi.
7. The Game Boy Advance linked to a GameCube, last. It is a live link like the others: two games that run, each in its own engine, with its own save, picture and buttons. Dolphin waits for each answer, so it comes first on one console with two games in front, then between two consoles once measured there. Never run.

Each step says what it does not reach. A system is offered only once two games written for it exchange data in the tests, and then only to the consoles fast enough for the game.

### Identity
The wireless of the DS, PSP and 3DS knows consoles by an address. Two with the same one do not meet. It belongs to a console and not to a player: it is made once on each, stays out of the saves that are shared, and is given by the host when a core needs it, never written in an engine manifest.

## Alternatives rejected
- **The network given to the game's sandbox**, for the cores that have sockets: each core would listen on the network of the home with code of its own, against 0020, and ask the player for addresses.
- **RetroArch's netplay**, which runs one game on both consoles in step: it shares one console, not two with a save each, and needs the same core, game and state on both sides.
- **The hash or the version of BathynomOS compared before a link**: simpler, and it parts two consoles at each update of one.
- **The connection to the other device in the engine**: every engine would hold keys and a network.
- **A bit at a time, as SameBoy's own callbacks give them**: eight exchanges for a byte.
- **The next byte guessed before the answer comes**: faster, and wrong without a way to take a frame back.
- **The link ended by HOME**: a trade cut by a message that arrives.

## Consequences
- The patches of four cores are ours to carry.
- Over a network each byte of a Game Boy costs a round trip. Trades and turns are slower to start; what is played in real time suffers first. To be measured with the network, and the games it does not suit are told.
- A cut in the middle of a trade does what it did with a cable, which on some games copies or loses what is traded. The saves of both consoles stay whole, each with its history ([0104](0104-what-a-console-keeps-of-its-home.md)).
- The data of another console reaches the core. A fault there is held by the sandbox of the game, as one in a game file is.

## What would change it
A core whose upstream takes the packet interface itself; a system whose games cannot bear the delay of any network, which is then offered on one console only.
