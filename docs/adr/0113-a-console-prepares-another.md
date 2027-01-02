# 0113: A console prepares the card of another

Status: accepted (2027-01-02). Extends [0008](0008-no-in-house-privileged-code.md) (one more unit that writes a disk) and [0060](0060-releases-signed-outside-ci.md) (the files of a release). Amends [0069](0069-a-family-with-a-kernel-of-its-own.md): a release holds the card of each family.

## Context
Until now, a computer with a card reader and a program that writes images was needed to install BathynomOS. Some players have neither: their only reader of microSD cards is the one of a handheld console.

Everything must work with a controller alone, and without a network once the files are there.

## Decision
**Settings > System > "Prepare another console"** writes the card or the USB drive that installs BathynomOS on another console: a PC, or a model of a [family](0069-a-family-with-a-kernel-of-its-own.md). The player chooses the console, in a list grouped by maker, then the card, and confirms that it is erased. They can play while it is written.

### What writes the card
- **systemd-pull does**, as for the updates ([0028](0028-updates-and-installation-by-systemd.md)). It reads a file of a release, checks it against `SHA256SUMS` and the signature of that list with the key of the system, decompresses it, and writes it where it is told. `--offset=` puts the boot loader of a model in its place.
- **`bathynomos-write-card@<disk>.service`** runs `bathynomos-card`, which starts systemd-pull for each file. systemd opens the disk as the standard output of the unit, and the program runs as the player's user. It can write to that one disk, and to no other: no code of ours runs as root.
- **The unit refuses the disk that the system runs from**, as the preparation of a drive for games does ([0057](0057-games-on-a-second-drive.md)), through `/dev/bathynomos/install/<disk>`. The shell offers only disks that can be taken out, never one that keeps games of this console, nor the one that holds the release.
- **The shell leaves its request in `/run/bathynomos-card`**, which only the player's user reads. The request names a version and a machine, never a path to write to. The program keeps the progress there, so a shell that starts again shows where it is.
- **Only the disk that the player confirmed is erased.** The kernel gives each disk that comes a number of its own (`diskseq`), and another to the next card of the same reader. The shell reads it with the disk, and the program compares it before each file, twice a second during the writing, at the end, and before it erases what is not whole. A card changed in its reader during the writing may so get half a second of it. A name such as `sda`, which the next disk takes, decides nothing.
- **A card that is not whole starts nothing, but after a power cut.** The shell checks the signature of the list before it offers a release. systemd-pull checks it again for each file, with the digest of the file, and knows both only once all of it has passed. If one is wrong, or if the writing is stopped, the program erases the first megabyte, which holds the partition table and the boot loader. If the card was taken out, the console lost its power or the program itself was killed, nothing does: a card for a family then lacks its boot loader, which is written last, but a PC may start from a drive that lacks its end, and fail later, where dm-verity finds it. The console shows no "ready" for such a card.

### Where the files come from
- **A USB drive that holds the files of a release** comes first, and needs no network: `SHA256SUMS`, its signature, and the files of the console to prepare.
- **Otherwise the latest release**, over the network. Nothing is kept on the console: the image goes from the network to the card, so a console with a full drive can do it.
- **The version is the one of the release**, and may be newer than that of the console.
- **The list shows only what the release holds.** A family that is not in it does not show.

### What a release gains
For each family with a card, the image of the installer, compressed with xz, and a small file for each model with its boot loader: `bathynomos-installer-<family>_<version>.arm64.raw.xz` and `bathynomos-loader-<family>_<version>.<machine>.bin`. The alternative, a whole image for each model, would repeat the same 2 GB nineteen times for the H700. xz is what the usual programs for writing images open too.

The job that signs a release ([0107](0107-releases-signed-in-protected-jobs.md)) treats the card of a family as the installation medium: it checks that the card starts the same kernel image as the update, signs what the firmware checks in it, and lists the card and the loaders. It gains `xz`, which Arch Linux installs with pacman, and no other program.

**0069 kept every card of a family out of the releases until a machine was tried.** This way of installing needs the files where a console finds them. The notes of a release say which families were not tried on a machine.

## Cost on a console with 1 GB
Nothing while no card is written: no service waits, and the stage is a page of the shell. While one is, systemd-pull decompresses with xz, whose dictionary is 1 MB at the level of a release, and the unit may not pass 192 MB, with what waits to be written counted. It runs behind a game for the processor and the drive. The program adds less than 1 MB to the image.

## Alternatives rejected
- **Writing from the shell or through udisks2**: the shell would need the right to write on disks, which every program of its session would then have for any purpose. The unit takes one disk, and writes only signed files on it. The rule of polkit does let the session start it on any disk but the system's, as for a drive for games ([0057](0057-games-on-a-second-drive.md)): that only disks that can be taken out are offered is up to the shell.
- **systemd-repart, as for an installation**: it makes a disk from the running system, which is that of this console and not of the other.
- **Keeping the image on the console first**: 2 GB that many do not have free, and twice the time.
- **Cloning this console**: the processor and the kernel of the other differ, and games, profiles and saves would go with it.

## How it is checked
- Unit tests of the program with a stand-in for systemd-pull: the image and the loader in their places, a card that is not whole, a file that is not a disk.
- The walk of the navigation graph goes through the stage with cards and a network that come and go.
- A level 3 scenario prepares a virtual disk from a drive that holds a release, without a network, and compares it with the release.
- The signing job refuses a release without the card of a family. It lists the loaders that it is given, and does not know which machines there are: `release pack` fails if one is missing.
- Unverified: the download in a virtual machine, a real card, and a console that starts from it.

## What would change it
A model that the loader can tell apart by itself: one file for the family, and one row in the list.
