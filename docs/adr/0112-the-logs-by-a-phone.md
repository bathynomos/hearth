# 0112: The logs of a console, taken with a phone

Status: accepted (2027-01-01). Amends [0020](0020-offline-first-and-player-engines.md) (one more service listens, while one page of Settings is open). Gives to an installed console the export of logs that [0008](0008-no-in-house-privileged-code.md) and [0061](0061-a-drive-that-tests-a-machine.md) foresaw.

## Context
A console that misbehaves at a player's home tells why in its journal, and the player has no way to read it. 0061 writes the logs of a machine on a drive, for who lends one, and needs a computer to read it. Most players have a phone, a browser on it, and a way to send a file to someone.

The journal is not made to be given. It holds hardware addresses, the addresses of the network and, in the words of programs that are not ours, the names of networks and files.

## Decision
**Settings > System > "Problem report" shows a QR code.** A phone on the same network scans it, a page opens, and its one button downloads one file. The player sends that file to whom they want. The console sends nothing by itself, and there is no account and no server.

### What listens, and when
- **Nothing listens but while the stage shows a code.** Leaving it, the sleep of the console, another network or ten minutes end it. The player may take the file as many times as they like until then.
- **A program of its own faces the network**, `bathynomos-logs`. The shell connects to its socket, which starts it, and the program ends with that connection; the shell then stops the unit too. The shell never opens a network socket, as in [0047](0047-a-phone-as-second-screen.md) and [0070](0070-one-home-of-paired-devices.md).
- **Its unit is one of the system**, with an account of its own that owns nothing, and the group that reads the journal, which the player's account is not in. It sees the journal, what the kernel says of the machine and its own files: no game, no save, no setting, no bus and no device. Not an account made for each run, `DynamicUser=`: systemd then shows the program the whole console, read only, and drops the empty root of the unit without a word. It has no privilege, and [0008](0008-no-in-house-privileged-code.md) stands.
- **The address filter of the unit** leaves the private IPv4 addresses only.

### Who is answered
- **The address holds a word of 128 random bits**, drawn each time. Two requests are answered, the page and the file. Anything else gets the same empty error 404, a wrong word as a wrong address.
- **Senders outside the subnet of the interface are refused**, and the connection is closed without an answer.
- **The `Host` of a request is checked**, so a website open on the phone cannot reach the page under a name of its own.
- **A game whose engine has the network** ([0083](0083-the-network-of-a-program.md)) can reach the address of the console, and does not know the word.
- **Requests have limits**: 8 KiB, ten seconds to arrive, and eight connections at once.
- **IPv4 only, at a private address.** Every home network gives one, and its address is short, which makes a code of large squares. The program looks for it before it prepares the file, and waits ten seconds for one that comes late. A network that gives none, as one of IPv6 alone, is told as one that the console is not on.

### What remains
The page and the file travel in plain HTTP. No authority certifies a console in a home, and a browser shows a certificate of its own making as a danger, which teaches the wrong thing.
- **Someone who listens on the same network** reads the address, then the file. On Wi-Fi with a password, that is someone who has the password and is there at that moment; on an open network, anyone in range. What follows is taken out of the file for that reason too.
- **Someone who controls that network** can give the phone another file.
- **Whoever sees the television** can scan the code.
- **A device of the network that holds the eight connections** keeps the phone from the file for as long as it does. It gets nothing by it.

### The file
A ZIP, which phones open by themselves, `bathynomos-logs-<version>-<date>.zip`:

| Part | Content |
|---|---|
| `machine.toml` | What the kernel says of the machine, as on the drive of 0061, with the version and the state of its two slots |
| `this-start.log`, `1-start-ago.log` and on | The journal of the last five starts, kernel included, one line for each entry |

The text stops at 8 MiB. The newest entries are taken first, so the oldest are those that miss. The journal itself is kept over restarts, in 256 MB at most, as before.

**What tells of a person or of one console is taken out before the program listens.** Each thing leaves a placeholder that stays the same in the whole file, `<name-1>`, `<hardware-address-2>`, so that one network or one file can be followed without being known.
- The shell gives the names that it knows: profiles, networks, devices, those paired by Bluetooth among them, and the titles of the games on the console.
- What the kernel says that a Bluetooth device is called is learnt as a name too, then looked for in the rest.
- What the services of the network quote is learnt as a name, then looked for in the rest.
- Anything else that a program quotes is taken for a name, except a short list of states and settings.
- Paths in the places that hold what the player brought, addresses of the web and of mail, IP and hardware addresses, serial numbers, passwords, tokens, UUIDs, the identifier of the machine and long words that look drawn or computed go by their shape. In doubt, more goes than has to: a path that is not quoted takes the rest of its line, unless a known error follows it, and a serial number always does.
- The EDID of displays and the serial numbers of drives are not in `machine.toml`.

**What stays**: the models of the machine and of its parts, those of USB devices, wired controllers among them, the versions, the dates. So does the digest of the file of a game, in the lines that say which game runs. It is the same on every console, so whoever has the same file can tell the game, and nobody can read a title from it. It is how a game that runs badly is found again.

**What cannot be promised.** The journal is the words of programs, most of them not ours.
- A name that the console does not know, written without quotes by a program that is not ours, stays. An engine that logs the title inside a game's own file is an example.
- A title made of digits alone is not looked for, since it may also be a clock or a size.
- What the kernel and the service manager name ends at the first colon and space: the rest of a file's name after one stays.
- A name of one or two letters stays, since it would be found in every word.
- A version of four numbers looks like an address, and goes. So does the model of a Bluetooth controller, which is also its name.

So the file is for someone the player trusts, and the page says that they choose who gets it.

### How a game runs
A game that runs badly left nothing in the journal. While one runs, and at no other time, the shell writes a line every ten seconds: the clocks of the processor and of the graphics, each with the limit that heat and power leave it, and the temperatures. What the kernel has turned off, such as the second graphics of a laptop, is left asleep and not told. A command of the player never waits for a measure. At the first line of a game, another tells the range of each clock and what cools the machine.
- They come from the generic files of the kernel: `cpufreq`, `devfreq`, `hwmon`, the thermal zones, and those of the Intel drivers, which have neither. No machine is named, and no process is started. The files of Intel's `xe` driver come from its documentation and are unverified.
- The line is in the ordinary journal, on every console. A console that is sent the question afterwards has the answer.
- Once at each start, the shell also tells the version of the system, and whether the player's programs can have the processor run virtual machines.

### The code
`QrCode`, in the design system, is the one way to draw a code. The second screen ([0047](0047-a-phone-as-second-screen.md)) and the catalogues ([0053](0053-catalogues-for-every-player.md)) will show theirs with it. It is black on white in both themes, since many phones do not read the contrary, and its squares are whole pixels.

### What is not ours
- **`qrcode`** makes the code and **`httparse`** reads the requests: two small crates that need no other.
- **The server around it is a page of Rust**, with threads. A whole server, such as hyper, would bring an asynchronous runtime to a program that answers two fixed requests.
- **`rqrr`** reads the code in the tests, and is not in the image.

## Cost on a console with 1 GB
Nothing while the page is closed but a socket of systemd. The program held 10 MB at its peak on a small journal, and its unit may not pass 256 MB. During a game, the shell reads, every ten seconds, two small files for each clock and one or two for each temperature. That is some ten on a small board. A PC may have a clock for each thread of its processor, and then a hundred files or so. Measured on a PC, not on a console.

## Alternatives rejected
- **On a USB drive**: it needs a drive and a computer, and 0061 keeps it for a machine that does not start.
- **The console sends the logs to us**: a server, a consent and data of players to keep.
- **The code holds the logs**: 3 KB at most.
- **A certificate that the console makes**: the browser's warning looks like an attack, and a phone cannot check it against the code.
- **The stage shows the address as text too**: a word of 22 characters to type on a phone, and design rules keep addresses off the screen.
- **The program in the session of the player**, as `bathynomos-sync`: it would need the account of the player to read the whole journal, and with it every program of the session.

## How it is checked
- Unit tests for what is taken out, for slow, endless, malformed and stray requests, and for the stage: opened, left, without a network, asleep.
- The level 3 scenario `problem-report` opens the stage with a gamepad, reads the code from the picture of the screen, takes the file as a phone would, and checks that nothing listens before and after. It looks in the file for the kernel, the shell and the placeholder of the address of the console, which must not be there itself. It runs on a PC, on a 64-bit ARM machine and on the image of each family.
- Unverified: a phone that scans the code of a television.

## What would change it
A name found in a file that a player gave; a way for a browser to trust a device of the home.
