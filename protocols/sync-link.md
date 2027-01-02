# The link between the shell and `bathynomos-sync`

`bathynomos-sync` alone speaks to the other devices of the home
([ADR 0070](../docs/adr/0070-one-home-of-paired-devices.md)). It holds nothing:
the shell keeps the library, the list of devices and the key that signs its
entries, and answers the program over this link. The crate `bathynomos-sync` has
both ends. What crosses it is of the types of `bathynomos-peer`.

- **Socket**: `$XDG_RUNTIME_DIR/bathynomos-sync`, of `bathynomos-sync.socket`, mode
  0600. The shell connects while a device is paired or being paired, and at no
  other time. This starts `bathynomos-sync.service`, which serves one connection
  and ends with it, so nothing listens on the network without the shell.
- **The end**: once a connection is over, the shell stops the service and waits
  until it is gone, before it connects again. When it leaves, it does the same
  with `Client::end`. A program that was taken
  over would otherwise stay on the network, and answer in the place of the next.
- **Again**: when the program ends first, the shell connects again after
  250 ms, then after twice as long each time, up to two minutes, and from the
  beginning once a program stood for ten minutes. The units have no limit of
  starts for this reason. A new program knows nothing but what the store says:
  the shell tells it again its friends, the games to bring, and whether games
  wait.

## Frames

A stream of frames each way:

| Bytes | Content |
|---|---|
| 1 | Kind |
| 8 | Number that a question and its answer share, 0 for the rest |
| 4 | Size of the JSON |
| 4 | Size of the bytes that follow it |
| … | The JSON, then the bytes |

Numbers are big-endian. The JSON is written as that of the devices, with names
in kebab-case (`home/bathynomos-sync/src/message.rs`).

| Kind | From | Content | JSON at most |
|---|---|---|---|
| 1 Start | shell | The settings of the node, with the transport key. The first frame, once | 1 MiB |
| 2 Started | program | The port on which it listens, or why it cannot. Once; calls may come before | 1 MiB |
| 3 Event | program | An `Event` of the node | 1 MiB |
| 4 Command | shell | A method of `Node` that answers nothing | 1 MiB |
| 5 Call | program | A call of `Store`, or the socket of a game that another console links to | 36 MiB |
| 6 Ask | program | What another device asks of a program of this console | 1 MiB |
| 7 Reply | shell | The answer to a call or an ask | 36 MiB |
| 8 Request | shell | A request for another device | 36 MiB |
| 9 Answer | program | The answer to a request or a link | 36 MiB |
| 10 Link | shell | A game to link to one of another console, with its socket | 1 MiB |

- **Bytes** follow a call or a reply alone. They are a cover, of 16 MiB at
  most, or small files one after the other, of 4 MiB together.
- **Files** cross as descriptors (`SCM_RIGHTS`), one, with the first byte of a
  reply to `source` or `sink`. The bytes of a file over 1 MiB are never in a
  frame.
- **Linked games**: the socket of a game ([`game-link.md`](game-link.md))
  crosses in the same way, with the link that the shell asks for, or with its
  reply to the other console that does. The program then carries the packets
  itself, until the game, the other console or the program is gone: the socket
  closes, which is the end of the link for the game.
- **Several at once**: up to 16 calls and 4 asks, which together hold 64 MiB
  at most. The program waits for a reply before it goes beyond. A call counts
  until its reply, even once the program has given it up. The next program
  is connected to only once no call of the one before is under way. Its asks
  may still wait for a player, and count among the 4 of the next one: an ask
  beyond is answered as by a service that is not there.
- **Time**: the program gives up a call after 60 s and an ask after 30 s. The
  calls that read, copy or delete a whole game, or wait for the disk
  (`receive`, `received`, `learn_small_files`, `commit`, `abandon`,
  `remove_game`) last as long as they need. The shell gives up a request
  after five minutes, and a program that has not started after one. An end
  that leaves what it is sent unread for 30 s is left.

## What the shell trusts

Nothing: the program reads what the network sends, and may do what someone else
wants. The end of the shell enforces the following.

- **The link ends** upon a frame of an unknown kind, too large, or that the
  program may not send, an answer that was never asked, more at once than
  allowed, and any descriptor from the program.
- **A call that cannot be read fails alone.** Its content comes from another
  device, which could otherwise cut the link at will, for instance with JSON
  one level too deep.
- **A device is paired** only when the player confirmed its digits: `Paired`
  must follow `Compare` and the answer of the player, which names the digits,
  for the same introduction, which proves the transport key. Names are checked
  before they are shown.
- **A file to read** is refused by the shell if its descriptor could write.
- **A file to write** is checked only once nobody has it open for writing,
  which the kernel tells by granting a read lease, and is not given again
  after that, nor while it is checked. The same holds for all the files of an
  item before it is committed. An item is offered, written to, checked or put in
  place, one at a time: a call waits for the one before. The program closes a file before it calls `received`.
- **What remains.** The program is believed when it says which device something
  comes from. One that was taken over can do what any paired device can, show
  digits of its choice, and read the saves and the games that the store offers.
  It can sign nothing.

## The sandbox

`bathynomos-sync.service` sees `/usr/lib`, its own file, its sockets, and nothing
else: no home, no `/var/lib/bathynomos`, no `/run`, no `/dev`, no `/proc`. It makes
sockets of IPv4, IPv6 and netlink only, so it can reach neither the bus nor any
other local socket. `home/bathynomos-sync/tests/systemd.rs` checks this under a
real service manager. A user manager cannot filter addresses or ports: the
program itself refuses those outside the home.
