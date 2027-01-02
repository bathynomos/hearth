# 0115: A console prepares the card of another

Status: accepted (2027-01-02). Extends [0008](0008-no-in-house-privileged-code.md) (one more unit that writes a disk) and [0060](0060-releases-signed-outside-ci.md) (the files of a release). Amends [0069](0069-a-family-with-a-kernel-of-its-own.md): a release holds the card of each family.

## Context
Until now, a computer with a card reader and a program that writes images was needed to install BathynomOS. Some players have neither: their only reader of microSD cards is the one of a handheld console.

Everything must work with a controller alone, and without a network once the files are there.

## Decision
**Settings > System > "Prepare another console"** writes the card or the USB drive that installs BathynomOS on another console: a PC, or a model of a [family](0069-a-family-with-a-kernel-of-its-own.md). The player chooses the console, in a list grouped by maker, then the card, and confirms that it is erased. They can play while it is written.

### What writes the card
- **systemd-pull does**, for every file of a release, as for the updates ([0028](0028-updates-and-installation-by-systemd.md)). It reads a file of a release, checks it against `SHA256SUMS` and the signature of that list with the key of the system, decompresses it, and writes it where it is told. `--offset=` puts the boot loader of a model in its place.
- **`bathynomos-write-card@<disk>.service`** runs `bathynomos-card`, which starts systemd-pull for each file. systemd opens the disk as the standard output of the unit, and the program runs as the player's user. It can write to that one disk, and to no other: no code of ours runs as root.
- **The unit refuses the disk that the system runs from**, as the preparation of a drive for games does ([0057](0057-games-on-a-second-drive.md)), through `/dev/bathynomos/install/<disk>`. The shell offers only disks that can be taken out, never one that keeps games of this console, nor the one that holds the release.
- **The shell leaves its request in `/run/bathynomos-card`**, which only the player's user reads. The request names a version and a machine, never a path to write to. The program keeps the progress there, so a shell that starts again shows where it is.
- **Only the disk that the player confirmed is erased.** The kernel gives each disk that comes a number of its own (`diskseq`), and another to the next card of the same reader. The shell reads it with the disk, and the program compares it before each file, twice a second during the writing, at the end, and before it erases what is not whole. A card changed in its reader during the writing may so get what was on its way to the other. A name such as `sda`, which the next disk takes, decides nothing.
- **A card that is not whole starts nothing, but after a power cut.** The shell checks the signature of the list before it offers a release. systemd-pull checks it again for each file, with the digest of the file, and knows both only once all of it has passed. If one is wrong, or if the writing is stopped, the program erases the first megabyte, which holds the partition table and the boot loader. If the card was taken out, the console lost its power or the program itself was killed, nothing does: a card for a family then lacks its boot loader, which is written last, but a PC may start from a drive that lacks its end, and fail later, where dm-verity finds it. The console shows no "ready" for such a card.

### Where the files come from
- **A USB drive that holds the files of a release** comes first, and needs no network: `SHA256SUMS`, its signature, and the files of the console to prepare.
- **Otherwise the latest release**, over the network. Nothing is kept on the console: the image goes from the network to the card, so a console with a full drive can do it.
- **The version is the one of the release**, and may be newer than that of the console.
- **The list shows only what the release holds.** A family that is not in it does not show.

### hekate, for a Switch
A Switch starts its card by [hekate](https://github.com/CTCaer/hekate), which neither the image nor a release of BathynomOS holds ([0069](0069-a-family-with-a-kernel-of-its-own.md)). The card would start nothing without it, and a player without a card reader has no other way to add it.

- **The program takes it from its author.** It asks GitHub for the latest release of hekate, downloads the archive, and checks it against the digest that GitHub gives. That digest finds a damaged file. It does not prove who made it: that rests on the connection to GitHub and on the account of the author, as for anyone who downloads hekate by hand.
- **Or from the drive that holds the release**, when its archive is there, as its author named it. No network is needed then. The player put that file there: only its content is checked, that it is whole and is hekate's.
- **Before the card is erased**, so that a card is not lost for a file out of reach. Without the archive on the drive nor a connection, the stage says what to do, and offers no card. When the download fails later, the card stays as it was, and the stage says to check the network.
- **Its files join those of the first partition**, and its program goes to the root too, as `payload.bin`, where a chip inside the console looks for it. What tells hekate how to start BathynomOS, `bootloader/hekate_ipl.ini` and `bootloader/ini/`, stays that of the image.
- **Without mounting the card**, which takes root: the program copies what the partition holds to its own temporary directory, adds the files with mtools, which systemd-repart uses in the same way, and writes the result back.
- **BathynomOS does not ship it, and keeps no copy.** It sends nothing to a console either: the player starts hekate as they did before.

### What a release gains
For each family with a card, the image of the installer, compressed with zstd as the other files, and for the H700 a small file for each model with its boot loader: `bathynomos-installer-<family>_<version>.arm64.raw.zst` and `bathynomos-loader-<family>_<version>.<machine>.bin`. The alternative, a whole image for each model, would repeat the same 2 GB nineteen times for the H700.

The job that signs a release ([0107](0107-releases-signed-in-protected-jobs.md)) treats the card of a family as the installation medium: it checks that the card starts the same kernel image as the update, signs what the firmware checks in it, and lists the card and the loaders. It gains no other program.

**0069 kept every card of a family out of the releases until a machine was tried.** This way of installing needs the files where a console finds them. The notes of a release say which families were not tried on a machine.

## Cost on a console with 1 GB
Nothing while no card is written: no service waits, and the stage is a page of the shell. While one is, systemd-pull decompresses with a window of a few MB, and the unit may not pass 192 MB, with what waits to be written counted. It runs behind a game for the processor and the drive. hekate's files and the partition they join take about 20 MB of that memory for a few seconds. The program adds less than 1 MB to the image.

## Alternatives rejected
- **Writing from the shell or through udisks2**: the shell would need the right to write on disks, which every program of its session would then have for any purpose. The unit takes one disk, and writes only the signed files of a release on it, with hekate for a Switch. The rule of polkit does let the session start it on any disk but the system's, as for a drive for games ([0057](0057-games-on-a-second-drive.md)): that only disks that can be taken out are offered is up to the shell.
- **systemd-repart, as for an installation**: it makes a disk from the running system, which is that of this console and not of the other.
- **Keeping the image on the console first**: 2 GB that many do not have free, and twice the time.
- **hekate in the image of the Switch**: a release would carry what opens a console, and an old one until the next release.
- **A list of versions of hekate that were tried, with their digests in BathynomOS**: safer against a stolen account, but each new one would wait for a release of BathynomOS, and a console made since may need it.
- **Keeping the hekate of the card that is erased**: a blank card would have none, and the one it has may be old.
- **Writing the files with a library in Rust**: the one that is in use, fatfs, makes directories that fsck.vfat repairs.
- **Cloning this console**: the processor and the kernel of the other differ, and games, profiles and saves would go with it.

## How it is checked
- Unit tests of the program with a stand-in for systemd-pull: the image and the loader in their places, a card that is not whole, a file that is not a disk, and the files of hekate in a partition that fsck.vfat then finds clean.
- The archive of hekate 6.5.6 went on a virtual card that had the partition of the image, and came back file for file.
- The walk of the navigation graph goes through the stage with cards and a network that come and go.
- A level 3 scenario prepares a virtual disk from a drive that holds a release, without a network, and compares it with the release.
- The signing job refuses a release without the card of a family. It lists the loaders that it is given, and does not know which machines there are: `release pack` fails if one is missing.
- The card in a built-in reader, such as that of a Steam Deck, is offered as one in a USB reader is, and the internal memory of a console is not. This is read in the rules and the code of udisks2, and not seen on a machine.
- Unverified: the download in a virtual machine, GitHub's answer about the latest hekate, a real card, and a console that starts from it.

## What would change it
A model that the loader can tell apart by itself: one file for the family, and one row in the list.
