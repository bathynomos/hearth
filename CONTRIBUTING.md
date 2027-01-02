# Contributing to BathynomOS

BathynomOS is young and changes quickly. Before you start on anything larger than a fix, open an [issue](https://github.com/bathynomos/bathynomos/issues) to describe it, so that it fits what is already under way.

## Find your way

| Directory | Content |
|---|---|
| `system/` | The compositor, the shell and what starts, updates, repairs and tests the machine, in Rust, with the interface in QML |
| `games/` | The library of games, their engines, saves and recipes, the games of a computer, and the preparation tool |
| `media/` | What films, books and music need without an interface: their files, notes, drives and media servers, and the layout of novels |
| `interface/` | What every program that draws the interface shares: components, sounds, controllers, translations |
| `app/` | The application of multimedia, in a window or on a phone |
| `home/` | The exchanges between the devices of a home, and its service |
| `cores/` | The libretro cores: where each comes from, how it is built and how BathynomOS runs it |
| `libraries/` | The libraries that BathynomOS builds itself, from recipes like those of the cores |
| `protocols/` | The interfaces between the components |
| `image/` | The definition of the system image |
| `tests/` | The stand-ins and the games that the tests use, with the hardware twins and the virtual controllers of the virtual machines |
| `xtask/` | The development commands, run as `cargo xtask` |
| `tools/` | The generator and the checker of the navigation graph |
| `docs/` | Design documents and decision records |

[ARCHITECTURE.md](ARCHITECTURE.md) explains how these fit together, and the [documentation index](docs/README.md) lists everything else.

## Build and test

You need Linux and [rustup](https://rustup.rs/), which installs the Rust version the repository asks for. The interface needs Qt 6.8 or later, and the compositor and the game host need the development packages of a few system libraries. The [workspace action](.github/actions/workspace/action.yml) of our CI lists them all, by their Ubuntu names.

```sh
cargo test --workspace --locked
cargo test -p bathynomos-shell --test text_fits --locked   # after a change of a screen or of a text
```

This tests the logic, and also starts the real programs on a display held in memory, so it needs neither a graphics card nor a spare machine.

The complete system is built and started by CI, in virtual machines. To do the same yourself you need KVM and the tools that the [image workflow](.github/workflows/image.yml) installs on Arch Linux, mkosi and QEMU among them. On a 64-bit ARM machine, the same commands build the ARM image in the container that [its workflow](.github/workflows/image-arm64.yml) names:

```sh
cargo xtask image       # build the system image
cargo xtask vm          # start it and check that it boots
cargo xtask installer   # make the installation drive from it
cargo xtask self-test   # make the drive that tests a machine from it
```

The third command makes `out/installer/bathynomos-installer.raw`, a disk image to write to a USB drive, which erases that drive. A PC started from it offers to install BathynomOS on an internal disk of at least 32 GB, and erases everything on the disk you choose. The image is signed with a test key made on your computer, so Secure Boot must be off. So far this has only been done in virtual machines: do not try it on a PC whose data you need.

The last one makes `out/self-test/bathynomos-self-test.raw`, for a USB drive too. A machine started from it runs BathynomOS without installing anything, and the drive then holds a [report](docs/adr/0061-a-drive-that-tests-a-machine.md) on it, in a folder that any computer opens. The report names your devices, with some serial numbers and hardware addresses: read it before you publish it.

Some ARM machines need a kernel of their own, and so an image of their own ([ADR 0069](docs/adr/0069-a-family-with-a-kernel-of-its-own.md)). Their recipes and patches are in `image/arm64/<family>/`, and what their image adds is in `image/mkosi.profiles/<family>/`. For the Anbernic handhelds with an Allwinner H700, on a 64-bit ARM machine:

```sh
cargo xtask image --family h700        # build their kernel, their boot loaders and the image
cargo xtask card h700 rg35xx-h         # make the card of one of them, named in image/arm64/h700/loaders/machines
cargo xtask card h700 rg35xx-h --self-test   # the same, as the drive that tests a machine
```

The first command compiles a whole kernel, and does it again only when the recipes or the packages change. The cards are in `out/card/`. None has started a machine yet: the [guide for a first try](docs/first-try-h700.md) says what to look for.

The image of the Nintendo Switch is its card: `cargo xtask image --family switch` makes `out/image/switch/prod/bathynomos.raw`. Once it is written, the files of hekate go on its first partition, `BATHYNOMOS`, without replacing those that are there.

## Propose a change

1. Make one change per pull request, on a branch of its own. Name its issue on a line of its text: `Closes #N`, `Part of #N`, or `No issue`.
2. Follow the [working rules](AGENTS.md). They are short, and hold for people and coding agents alike.
3. Run the [checks](AGENTS.md#verification) that your change touches.
4. For a change to a screen, go through the [design review checklist](docs/design/review-checklist.md).
5. For a structural decision, add a short [decision record](docs/adr/README.md).

Everything in the repository is in English. By contributing, you agree that your work is published under the [GPL-3.0-or-later](LICENSE).
