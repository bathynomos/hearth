# 0113: The code of a 3DS game runs on the processor itself, in a virtual machine

Status: accepted (2027-01-02), on trial, not tried on a machine

## Context
On a small 64-bit ARM processor, the Nintendo 3DS is the heaviest system that BathynomOS runs. Its core, Azahar, translates the game's 32-bit ARM code into 64-bit ARM code, and adds work to each access to memory. Yet many of these processors can run 32-bit ARM code as it is: in user mode only, which is where the code of a game runs.

An ordinary process is a poor place for it. The game's addresses must be where the game expects them, in the lowest 4 GiB, its system calls must reach the core and not Linux, and the kernel must be built for 32-bit programs, which those of the images are not bound to be.

## Decision
**Where the processor can, the game's code runs directly, in user mode of a small virtual machine** made with Linux's KVM. Its memory is the core's own, seen through page tables that follow the game's. About two hundred instructions of BathynomOS, the monitor, run above the game in it: they hand the registers over at each system call, fault or end of time. There is no guest system.

**Azahar's translator does the rest**, for a moment at a time:
- an access to memory that the cache of the graphics watches;
- code that the game may write, which could change under the processor;
- the vectors of the 3DS's floating point, which ARMv8 dropped. Some processors ignore them without a word and compute a wrong result, so code is read before it runs, and the instruction that could turn them on becomes a call to the monitor;
- any instruction that the processor refuses.

**The time of the game follows the time that its code ran**, since a processor that runs it directly counts no instructions. The virtual machine's own timer ends the code's turn, and what Linux ran meanwhile is not counted beyond that turn.

**The core tries it out before each game, and falls back.** It makes a virtual machine, checks that a few instructions do what they do on the console and that its timer stops them, and gives up after half a second. If anything is missing or differs, the game is translated as before, and on 64-bit ARM the journal says why. Elsewhere the core is built without this way. So no list of machines is kept: one needs a processor that takes 32-bit code in user mode, and a kernel with KVM and pages of 4 KiB, started at the level of the processor that KVM needs. Once a game has started there is no way back: a failure of KVM then ends it like a crash.

**It is on trial.** One setting of the developer mode, "Speed trials", off by default, covers every way of running games that real games have not proven yet. An engine gives its trials in its manifest ([engine protocol](../../protocols/engine-manifest.md)). When a game closes, the journal says how long its code ran directly, how often it stopped and what each stop cost, and how much was translated. A trial leaves the setting, for all machines or none, once those figures and played games are good.

### The sandbox
`/dev/kvm` is a wide door to the kernel: a game that took over the core could look for a fault in KVM. Therefore:
- a game has it only when the manifest of its engine asks for it (`virtual-machine`) and while the trials are on;
- it is given on the processors that the manifest names, 64-bit ARM alone here;
- an engine that the player brings cannot ask for it;
- the rest of the sandbox stays as it is, and the game itself sees neither the device nor the host: a page of its virtual machine is either its own memory or nothing.

What is left is the risk of a fault in KVM, reached through a fault in the core. Before the trial ends, that risk is weighed again against the measured gain.

## Alternatives rejected
- **32-bit code in a process of its own**, its system calls caught by Linux. It needs a kernel built for 32-bit programs and a second process that shares the game's memory, and each call costs two changes of process.
- **The whole game translated ahead of time.** What it makes contains the game, so it could only be made on the console of each player, and every game would need its own work.
- **The device opened by the shell and handed over.** KVM ties a virtual machine to the process that made it, so the shell cannot make it for the game.
- **A list of processors that can.** It would be wrong for the next one; the trial of the core is not.
- **No setting, on everywhere at once.** Nobody has played a real game with it yet.

## Cost on the smallest machine
Nothing while the setting is off. With it on, a game has one virtual machine with a processor for each of the console's, two or four, which all run on the thread that the translator uses. 70 MiB of addresses are reserved, and take memory only where used: about 200 KB at once, then 4 KiB of page table for each 2 MiB that the game touches, and copies of code that take at most 4 MiB. The kernel keeps its own tables of the game's memory besides. There is no wake-up while the game is paused. The library of the core grows by about 50 KB.

## Consequences
- Azahar has one more patch, `0014-run-the-game-s-code-directly.patch`, with the monitor in assembly. It is compiled for 64-bit ARM only, and must follow each update of the core.
- A level 2 test plays the test game with the trials on, and expects what it shows without. CI has no machine with KVM, so there it proves the fallback. The direct way was tried in an emulated machine with KVM, where free programs showed the pictures that translation shows. That says nothing of the speed.
- The saved states of Azahar, which BathynomOS does not use, would leave two pages of the console to the translator once loaded.
- Unverified: the gain on a real machine, real games, and the heat that comes with it.
