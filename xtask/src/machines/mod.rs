//! The machines with a 64-bit ARM processor that the image has the drivers for, found in the
//! device trees that Linux publishes (ADR 0059).
//!
//! From the kernel's package, it follows what the storage, the USB ports, the display and the
//! GPU of each machine depend on, and looks for a driver of each. It writes the modules that
//! start all these machines, which go in the initrd, and a report of what is covered and what
//! lacks. That a driver exists does not prove that it works.
//!
//! Of the machines it finds, it also reports the sound: none is left out for want of it.
//!
//! The firmware of some laptops starts UEFI programs but gives no device tree: the kernel image
//! holds theirs (ADR 0096). These are the machines that systemd recognizes, and the command
//! writes the lists of their device trees and of the firmware that these ask for.
//!
//! With U-Boot's source, it also lists the boards that it can give a boot loader (ADR 0095).

mod boards;
mod kernel;
mod sound;
pub mod tree;
mod ucm;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};

use self::boards::Board;
use self::kernel::{Driver, Kernel};
use self::sound::{Card, Sound};
use self::tree::Tree;
use self::ucm::Profiles;

/// What the image is configured with, and what is read.
const MODULES: &str = "image/mkosi.conf.d/arm64/mkosi.conf.d/machines.conf";
const REPORT: &str = "docs/arm-machines.md";
const DEVICE_TREES: &str = "image/arm64/laptops/device-trees";
const FIRMWARE: &str = "image/arm64/laptops/firmware";

/// What installs the sound profiles in the image, or those of the packages it is given.
const SOUND_PROFILES: &str = "image/arm64/sound-profiles.sh";

/// GPUs without OpenGL ES 3, which BathynomOS draws with.
const OLD_GPUS: [&str; 5] = [
    "arm,mali-300",
    "arm,mali-400",
    "arm,mali-450",
    "brcm,bcm2835-v3d",
    "vivante,gc",
];

#[derive(clap::Args)]
pub struct Args {
    /// The directory where the packages of the kernel, of its firmware, of the sound profiles
    /// and of systemd are unpacked.
    #[arg(long)]
    packages: PathBuf,
    /// U-Boot's source, as `image/arm64/fetch-u-boot.sh` fetches it.
    #[arg(long)]
    u_boot: PathBuf,
    /// Only check that the written files are those of this kernel.
    #[arg(long)]
    check: bool,
}

pub fn run(args: &Args) -> Result<()> {
    let root = crate::repo_root();
    let machines = Machines::read(&args.packages, &profiles(&args.packages, &root)?)?;
    let processors = boards::processors(&root)?;
    let boards = boards::find(&args.u_boot, &processors, machines.covered())?;
    let mut stale = Vec::new();
    for (file, content) in [
        (MODULES, modules(&machines)),
        (REPORT, report(&machines, &boards)),
        (boards::TABLE, boards::table(&boards)),
        (DEVICE_TREES, trees(&machines)?),
        (FIRMWARE, firmware(&machines)),
    ] {
        let path = root.join(file);
        if args.check {
            let written = path.exists().then(|| fs::read_to_string(&path)).transpose();
            if written.with_context(|| format!("cannot read {file}"))? != Some(content) {
                stale.push(file);
            }
        } else {
            let dir = path.parent().context("no directory")?;
            fs::create_dir_all(dir)?;
            fs::write(&path, content).with_context(|| format!("cannot write {file}"))?;
        }
    }
    if !stale.is_empty() {
        bail!(
            "{} are not those of these packages and this U-Boot: run `cargo xtask machines --packages {} --u-boot {}`",
            stale.join(" and "),
            args.packages.display(),
            args.u_boot.display()
        );
    }
    Ok(())
}

/// The sound profiles of `packages`, with the changes that the image makes to them.
fn profiles(packages: &Path, root: &Path) -> Result<Profiles> {
    let dir = tempfile::tempdir()?;
    let status = Command::new(root.join(SOUND_PROFILES))
        .arg(packages)
        .env("SRCDIR", root)
        .env("BUILDDIR", dir.path().join("build"))
        .env("DESTDIR", dir.path())
        .status()
        .with_context(|| format!("cannot run {SOUND_PROFILES}"))?;
    ensure!(status.success(), "{SOUND_PROFILES} failed: {status}");
    Profiles::read(dir.path())
}

/// The machines of a kernel's device trees.
struct Machines {
    /// Those that have every part a console starts with.
    complete: Vec<Machine>,
    /// How many of the others there are for each reason.
    left_out: BTreeMap<LeftOut, u32>,
}

impl Machines {
    fn read(packages: &Path, profiles: &Profiles) -> Result<Self> {
        let kernel = Kernel::read(packages)?;
        let recognized = recognized(packages)?;
        let trees = packages.join("boot/dtbs");
        let mut machines = Self {
            complete: Vec::new(),
            left_out: BTreeMap::new(),
        };
        for path in device_trees(&trees)? {
            let blob =
                fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
            let tree = Tree::parse(&blob).with_context(|| path.display().to_string())?;
            let name = path.strip_prefix(&trees)?.with_extension("");
            match Machine::read(&tree, &name, &kernel, profiles) {
                Ok(mut machine) => {
                    let id = tree.compatible(0).first().copied().unwrap_or_default();
                    if recognized.contains(id) {
                        machine.laptop = Some(Laptop {
                            id: id.to_owned(),
                            tree: path.strip_prefix(&trees)?.to_owned(),
                            firmware: tree
                                .all_firmware()
                                .into_iter()
                                .filter(|name| kernel.has_firmware(name))
                                .map(str::to_owned)
                                .collect(),
                        });
                    }
                    machines.complete.push(machine);
                }
                Err(reason) => *machines.left_out.entry(reason).or_default() += 1,
            }
        }
        ensure!(
            !machines.complete.is_empty(),
            "no machine in {}",
            trees.display()
        );
        Ok(machines)
    }

    fn covered(&self) -> impl Iterator<Item = &Machine> {
        let complete = self.complete.iter();
        complete.filter(|machine| machine.missing.is_empty())
    }

    fn laptops(&self) -> impl Iterator<Item = &Laptop> {
        self.covered().filter_map(|machine| machine.laptop.as_ref())
    }
}

/// The first identifiers of the machines that systemd recognizes by what their firmware says
/// of them, and whose device tree the kernel image therefore can give.
fn recognized(packages: &Path) -> Result<HashSet<String>> {
    let dir = packages.join("usr/lib/systemd/boot/hwids/aa64");
    let mut ids = HashSet::new();
    for entry in fs::read_dir(&dir).with_context(|| format!("cannot list {}", dir.display()))? {
        let path = entry?.path();
        let text = fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
        let machine: serde_json::Value =
            serde_json::from_slice(&text).with_context(|| path.display().to_string())?;
        // The others are for an update of the firmware itself.
        if let Some(id) = machine["compatible"].as_str() {
            ids.insert(id.to_owned());
        }
    }
    Ok(ids)
}

/// The device trees in `dir`, but for the `-el2` ones, for systems that replace the
/// machine's hypervisor: no firmware gives them.
fn device_trees(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut dirs = vec![dir.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(&dir).with_context(|| format!("cannot list {}", dir.display()))? {
            let path = entry?.path();
            if path.is_dir() {
                dirs.push(path);
            } else if device_tree_name(&path).is_some_and(|name| !name.ends_with("-el2")) {
                found.push(path);
            }
        }
    }
    found.sort_unstable();
    Ok(found)
}

/// The name of a device tree, if `path` is one.
fn device_tree_name(path: &Path) -> Option<&str> {
    path.file_name()?.to_str()?.strip_suffix(".dtb")
}

/// Why a machine is not looked into, in the order of the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum LeftOut {
    Storage,
    Usb,
    Screen,
    Gpu,
    OldGpu,
}

impl LeftOut {
    fn as_str(self) -> &'static str {
        match self {
            Self::Storage => "Without storage",
            Self::Usb => "Without a USB port",
            Self::Screen => "Without a screen or an output for one",
            Self::Gpu => "Without a GPU",
            Self::OldGpu => "With a GPU that stops before OpenGL ES 3",
        }
    }
}

/// What a device is to a console, by the names that the specification of device trees
/// recommends and those that makers use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Storage,
    /// A bus where storage may be, which a device tree does not tell.
    StorageBus,
    Usb,
    /// It shows a picture: a panel, or an output for a screen.
    Screen,
    /// It takes part in the picture that a screen shows.
    Display,
    Gpu,
}

impl Role {
    fn of(tree: &Tree, node: usize) -> Option<Self> {
        let compatible = tree.compatible(node);
        if compatible
            .iter()
            .any(|&id| matches!(id, "dp-connector" | "hdmi-connector"))
        {
            return tree.is_linked(node).then_some(Self::Screen);
        }
        match tree.name(node) {
            "gpu" => Some(Self::Gpu),
            "mmc" | "sdhci" | "ufs" | "ufshc" => Some(Self::Storage),
            "pci" | "pcie" => Some(Self::StorageBus),
            "usb" => Some(Self::Usb),
            "displayport-controller" | "dp" | "edp" | "hdmi" | "hdmi-tx" | "panel" => {
                Some(Self::Screen)
            }
            "display-controller" | "display-engine" | "display-subsystem" | "dsi" | "hvs"
            | "lcd-controller" | "vop" | "vpu" => Some(Self::Display),
            _ => compatible
                .iter()
                .any(|id| id.contains("v3d"))
                .then_some(Self::Gpu),
        }
    }
}

/// What starts a device: the modules of all it depends on, and what lacks.
#[derive(Debug, Clone, Default)]
struct Needs {
    modules: BTreeSet<String>,
    /// The devices without a driver, and the files of firmware that a GPU lacks.
    missing: BTreeSet<String>,
}

impl Needs {
    fn of(tree: &Tree, kernel: &Kernel, node: usize, role: Role) -> Self {
        let mut needs = Self::default();
        if role == Role::Gpu {
            let firmware = tree.firmware(node).into_iter();
            let lacking = firmware.filter(|name| !kernel.has_firmware(name));
            needs.missing.extend(lacking.map(str::to_owned));
        }
        let linked = matches!(role, Role::Screen | Role::Display);
        needs.follow(tree, kernel, vec![node], linked);
        needs
    }

    /// Adds what `devices` need, themselves included, and returns all the devices met. With
    /// `linked`, the video links are followed too.
    fn follow(
        &mut self,
        tree: &Tree,
        kernel: &Kernel,
        devices: Vec<usize>,
        linked: bool,
    ) -> BTreeSet<usize> {
        let mut seen = BTreeSet::new();
        let mut next = devices;
        while let Some(node) = next.pop() {
            if !seen.insert(node) {
                continue;
            }
            let compatible = tree.compatible(node);
            match kernel.driver(&compatible) {
                Some(Driver::BuiltIn) => {}
                Some(Driver::Module(module)) => {
                    self.modules.insert(module.to_owned());
                    self.modules
                        .extend(kernel.created_by(module).iter().cloned());
                }
                None => {
                    self.missing.insert(compatible[0].to_owned());
                }
            }
            next.extend(tree.needs(node, linked));
        }
        seen
    }

    fn add(&mut self, other: Self) {
        self.modules.extend(other.modules);
        self.missing.extend(other.missing);
    }

    /// Adds those of `devices` that lack nothing, or else the one that lacks the least: one
    /// that works is enough.
    fn add_any(&mut self, devices: Vec<Self>) {
        let (working, others): (Vec<_>, Vec<_>) = devices
            .into_iter()
            .partition(|device| device.missing.is_empty());
        if working.is_empty() {
            let closest = others.into_iter().min_by_key(|device| device.missing.len());
            self.add(closest.unwrap_or_default());
        } else {
            working.into_iter().for_each(|device| self.add(device));
        }
    }
}

/// A machine that has every part, with a GPU that BathynomOS can draw with.
struct Machine {
    model: String,
    /// The path of its device tree in the kernel, without the extension.
    tree: PathBuf,
    /// Its own identifier.
    name: String,
    /// The identifier of its processor.
    processor: String,
    modules: BTreeSet<String>,
    missing: BTreeSet<String>,
    /// Its best sound card.
    card: Option<Card>,
    /// What the image gives it, if its firmware gives no device tree.
    laptop: Option<Laptop>,
}

/// What a machine that systemd recognizes needs from the image.
struct Laptop {
    /// The identifier by which systemd-stub chooses the device tree.
    id: String,
    /// Its device tree, in the directory of all of them.
    tree: PathBuf,
    /// The firmware that all its devices ask for and that the packages have.
    firmware: BTreeSet<String>,
}

impl Machine {
    fn read(
        tree: &Tree,
        path: &Path,
        kernel: &Kernel,
        profiles: &Profiles,
    ) -> Result<Self, LeftOut> {
        let devices: Vec<_> = tree
            .devices()
            .filter_map(|node| Some((node, Role::of(tree, node)?)))
            .collect();
        let has = |role| devices.iter().any(|&(_, of)| of == role);
        let storage = if has(Role::Storage) {
            Role::Storage
        } else {
            Role::StorageBus
        };
        for (role, reason) in [
            (storage, LeftOut::Storage),
            (Role::Usb, LeftOut::Usb),
            (Role::Screen, LeftOut::Screen),
            (Role::Gpu, LeftOut::Gpu),
        ] {
            if !has(role) {
                return Err(reason);
            }
        }

        let of_role = |role| {
            let devices = devices.iter().filter(move |&&(_, of)| of == role);
            devices.map(move |&(node, role)| (node, Needs::of(tree, kernel, node, role)))
        };
        let mut needs = Needs {
            modules: kernel.created_built_in().clone(),
            ..Needs::default()
        };
        for role in [storage, Role::Usb] {
            needs.add_any(of_role(role).map(|(_, needs)| needs).collect());
        }
        for (_, display) in of_role(Role::Screen).chain(of_role(Role::Display)) {
            needs.add(display);
        }
        for (node, gpu) in of_role(Role::Gpu) {
            let old = |id: &&str| OLD_GPUS.iter().any(|gpu| id.starts_with(gpu));
            if tree.compatible(node).iter().any(old) {
                return Err(LeftOut::OldGpu);
            }
            needs.add(gpu);
        }
        let compatible = tree.compatible(0);
        let processor = compatible.last().copied().unwrap_or_default();
        Ok(Self {
            model: tree.model(),
            tree: path.to_owned(),
            name: compatible.first().copied().unwrap_or_default().to_owned(),
            processor: processor.to_owned(),
            modules: needs.modules,
            missing: needs.missing,
            card: sound::best_card(tree, kernel, profiles),
            laptop: None,
        })
    }
}

/// The configuration that puts in the initrd the modules of the machines covered.
fn modules(machines: &Machines) -> String {
    let modules: BTreeSet<_> = machines
        .covered()
        .flat_map(|machine| &machine.modules)
        .collect();
    let mut file = "\
# Written by `cargo xtask machines`: the modules with which every machine of
# docs/arm-machines.md reaches its first screen.

[Content]
KernelInitrdModules=
"
    .to_owned();
    for module in modules {
        let _ = writeln!(file, "        {module}");
    }
    file
}

/// The device trees that the kernel image holds, one per line.
fn trees(machines: &Machines) -> Result<String> {
    let mut trees = BTreeMap::new();
    for laptop in machines.laptops() {
        let tree = laptop.tree.to_str().context("a name that is not text")?;
        if let Some(other) = trees.insert(&laptop.id, tree) {
            bail!("{other} and {tree} are both for {}", laptop.id);
        }
    }
    // mkosi gives a device tree that is alone to every machine.
    ensure!(trees.len() != 1, "a single device tree cannot be chosen");
    Ok(lines(trees.into_values()))
}

/// The firmware that these device trees ask for, one file per line.
fn firmware(machines: &Machines) -> String {
    lines(machines.laptops().flat_map(|laptop| &laptop.firmware))
}

fn lines(items: impl Iterator<Item = impl Into<String>>) -> String {
    let items: BTreeSet<String> = items.map(Into::into).collect();
    items.into_iter().map(|item| item + "\n").collect()
}

fn report(machines: &Machines, boards: &[Board]) -> String {
    let mut by_processor: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    for machine in machines.covered() {
        let models = by_processor.entry(&machine.processor).or_default();
        models.insert(machine.model.as_str());
    }
    let mut lacks: BTreeMap<_, u32> = BTreeMap::new();
    for machine in &machines.complete {
        if let (Some(device), 1) = (machine.missing.first(), machine.missing.len()) {
            *lacks.entry(device).or_default() += 1;
        }
    }
    let mut file = format!(
        "\
# Machines with a 64-bit ARM processor

Written by `cargo xtask machines` from the kernel of the image ([ADR 0059](adr/0059-arm-machines-from-device-trees.md)). The numbers count device trees: a machine may have several, one for each version of its board.

{} machines have storage, a USB port, a screen or an output for one, and a GPU with OpenGL ES 3. The image has the drivers of all four for {} of them. **None is known to work until someone tries it**, and each needs firmware that starts UEFI programs from a USB drive, its own or one that BathynomOS provides. The Anbernic handhelds with an Allwinner H700 are not here: they have an image of their own, with another kernel, and none has been tried either ([ADR 0069](adr/0069-a-family-with-a-kernel-of-its-own.md), [first try](first-try-h700.md)). Neither is the Nintendo Switch, for the same reason.

## Expected to start

| Processor | Machines |
|---|---|
",
        machines.complete.len(),
        machines.covered().count()
    );
    for (processor, models) in by_processor {
        let models: Vec<_> = models.into_iter().collect();
        let _ = writeln!(file, "| `{processor}` | {} |", models.join("; "));
    }
    let laptops: BTreeSet<_> = machines
        .covered()
        .filter(|machine| machine.laptop.is_some())
        .map(|machine| machine.model.as_str())
        .collect();
    let laptops: Vec<_> = laptops.into_iter().collect();
    let _ = write!(
        file,
        "
## Recognized by their firmware

Their own firmware starts BathynomOS but gives no device tree: the kernel image holds it, and systemd chooses it ([ADR 0096](adr/0096-arm-laptops-with-uefi.md)).

{}.
",
        laptops.join("; ")
    );
    file.push_str(
        "
## With a boot loader of BathynomOS

Of those, the single-board computers for which `image/arm64/single-board` has a boot loader to build ([ADR 0095](adr/0095-boot-loaders-of-single-board-computers.md), which says which ones were), and the name of the file.

| Machine | File |
|---|---|
",
    );
    for board in boards {
        let _ = writeln!(file, "| {} | `{}.img` |", board.model, board.name);
    }
    file.push_str(
        "
## One step away

Machines that lack a single driver, or a single file of firmware for their GPU.

| Device or file | Machines |
|---|---|
",
    );
    let mut lacks: Vec<_> = lacks.into_iter().collect();
    lacks.sort_by_key(|&(_, count)| std::cmp::Reverse(count));
    for (device, count) in lacks {
        let _ = writeln!(file, "| `{device}` | {count} |");
    }
    file.push_str(&sound_report(machines));
    file.push_str(
        "
## Left out

By the first thing they lack in their device tree.

| Reason | Machines |
|---|---|
",
    );
    for (reason, count) in &machines.left_out {
        let _ = writeln!(file, "| {} | {count} |", reason.as_str());
    }
    file
}

/// What the machines covered can be expected to play, and what the others need for it.
fn sound_report(machines: &Machines) -> String {
    let mut count: BTreeMap<_, u32> = BTreeMap::new();
    let mut cards: BTreeMap<_, BTreeMap<_, (u32, BTreeSet<_>)>> = BTreeMap::new();
    let mut lacks: BTreeMap<_, u32> = BTreeMap::new();
    let mut without_card = 0;
    for machine in machines.covered() {
        let Some(card) = &machine.card else {
            without_card += 1;
            continue;
        };
        *count.entry(card.sound).or_default() += 1;
        if card.sound == Sound::Digital {
            continue;
        }
        let names = (&card.driver, &card.name, &card.outputs);
        let (trees, models) = cards
            .entry(card.sound)
            .or_default()
            .entry(names)
            .or_default();
        *trees += 1;
        models.insert(machine.model.as_str());
        if let (Some(part), 1) = (card.missing.first(), card.missing.len()) {
            *lacks.entry(part).or_default() += 1;
        }
    }
    let mut file = "
## Sound

What the machines expected to start can be expected to play, by their best sound card. Without a profile of `alsa-ucm-conf`, the sound server knows neither which controls open the way to an output nor when headphones are plugged in, and many cards stay silent. A machine counted for HDMI may have an analog output too, without a profile.

| Sound | Machines |
|---|---|
"
    .to_owned();
    for (sound, count) in count {
        let _ = writeln!(file, "| {} | {count} |", sound.as_str());
    }
    let _ = writeln!(
        file,
        "| No sound card that the command knows | {without_card} |"
    );
    for (sound, cards) in cards {
        let _ = write!(
            file,
            "
### {}

| Driver | Card | Outputs named in the device tree | Machines |
|---|---|---|---|
",
            sound.as_str()
        );
        let mut cards: Vec<_> = cards.into_iter().collect();
        cards.sort_by_key(|(_, (trees, _))| std::cmp::Reverse(*trees));
        for ((driver, name, outputs), (trees, models)) in cards {
            let models: Vec<_> = models.into_iter().collect();
            let _ = writeln!(
                file,
                "| `{driver}` | `{name}` | {} | {trees}: {} |",
                outputs.join(", "),
                models.join("; ")
            );
        }
    }
    if !lacks.is_empty() {
        file.push_str(
            "
### One step away from sound

Cards that lack a single driver, or a single file of firmware.

| Device or file | Machines |
|---|---|
",
        );
        let mut lacks: Vec<_> = lacks.into_iter().collect();
        lacks.sort_by_key(|&(_, count)| std::cmp::Reverse(count));
        for (part, count) in lacks {
            let _ = writeln!(file, "| `{part}` | {count} |");
        }
    }
    file
}

#[cfg(test)]
mod tests {
    use dtoolkit::model::{DeviceTree, DeviceTreeNode, DeviceTreeNodeBuilder, DeviceTreeProperty};

    use super::*;

    fn node(name: &str, properties: &[(&str, &[u8])]) -> Result<DeviceTreeNodeBuilder> {
        let mut node = DeviceTreeNode::builder(name)?;
        for &(name, value) in properties {
            node = node.property(DeviceTreeProperty::new(name, value)?);
        }
        Ok(node)
    }

    const CLOCKS: &[u8] = &[0, 0, 0, 1];
    const GPU_CLOCK: &[u8] = &[0, 0, 0, 1, 0, 0, 0, 7];
    const PANEL_END: &[u8] = &[0, 0, 0, 2];
    const DISPLAY_END: &[u8] = &[0, 0, 0, 3];
    const ONE: &[u8] = &[0, 0, 0, 1];

    /// A machine whose GPU has a clock, and whose display has a panel.
    fn blob(panel: &[u8], gpu: &[u8], panel_status: &[u8]) -> Result<Vec<u8>> {
        let link = |name, phandle, end| -> Result<_> {
            let end = node(
                "endpoint",
                &[("phandle", phandle), ("remote-endpoint", end)],
            )?;
            Ok(DeviceTreeNode::builder(name)?.child(end.build()).build())
        };
        let mut tree = DeviceTree::new();
        let root = tree.find_node_mut("/").context("no root")?;
        root.add_property(DeviceTreeProperty::new("model", b"Tablet\0".as_slice())?);
        root.add_property(DeviceTreeProperty::new(
            "compatible",
            b"maker,tablet\0maker,chip\0".as_slice(),
        )?);
        for child in [
            node(
                "clock-controller@1",
                &[
                    ("compatible", b"maker,clocks\0"),
                    ("phandle", CLOCKS),
                    ("#clock-cells", ONE),
                ],
            )?,
            node("gpu@2", &[("compatible", gpu), ("clocks", GPU_CLOCK)])?
                .child(node("zap-shader", &[("firmware-name", b"maker/gpu.mbn\0")])?.build()),
            node("mmc@3", &[("compatible", b"maker,mmc-v2\0maker,mmc\0")])?,
            node("usb@4", &[("compatible", b"other,usb\0")])?,
            node("usb@6", &[("compatible", b"maker,usb\0")])?,
            node(
                "remoteproc@7",
                &[
                    ("compatible", b"maker,sound\0"),
                    ("firmware-name", b"maker/sound.mbn\0maker/lacking.mbn\0"),
                ],
            )?,
            node(
                "display-controller@5",
                &[("compatible", b"maker,display\0")],
            )?
            .child(link("port", DISPLAY_END, PANEL_END)?),
            node("panel", &[("compatible", panel), ("status", panel_status)])?.child(link(
                "port",
                PANEL_END,
                DISPLAY_END,
            )?),
        ] {
            root.add_child(child.build());
        }
        Ok(tree.to_dtb())
    }

    /// The profiles of the sound cards of two makers, one of which names no jack.
    fn profiles() -> Result<Profiles> {
        let packages = tempfile::tempdir()?;
        for (path, jack) in [
            ("simple-card/Card.conf", "JackControl \"Headphones Jack\""),
            ("mt8183_mt6358_t/mt8183_mt6358_t.conf", ""),
        ] {
            let path = packages
                .path()
                .join("usr/share/alsa/ucm2/conf.d")
                .join(path);
            fs::create_dir_all(path.parent().context("no parent")?)?;
            let outputs = "SectionDevice.\"Speaker\" {\n}\nSectionDevice.\"Headphones\" {\n";
            fs::write(path, format!("{outputs}{jack}\n}}\n"))?;
        }
        Profiles::read(packages.path())
    }

    /// The packages of a kernel that has the driver of every device of the machine.
    fn packages(blob: &[u8]) -> Result<tempfile::TempDir> {
        let packages = tempfile::tempdir()?;
        for (path, content) in [
            ("boot/Image", b"\x01maker,mmc\0maker,usb\0".as_slice()),
            ("boot/dtbs/maker/tablet.dtb", blob),
            ("boot/dtbs/maker/tablet-el2.dtb", blob),
            (
                "usr/lib/modules/7/modules.builtin.modinfo",
                b"clk.alias=of:N*T*Cmaker,clocksC*\0clk.license=GPL\0",
            ),
            (
                "usr/lib/modules/7/modules.dep",
                b"kernel/gpio-shared.ko:\nkernel/gpu-drm.ko:\nkernel/gpu-power.ko:\nkernel/panel-thin.ko:\n",
            ),
            (
                "usr/lib/modules/7/modules.alias",
                b"# Aliases\nalias of:N*T*Cmaker,gpuC* gpu_drm\n\
                  alias of:N*T*Cmaker,gpu gpu_drm\nalias usb:v1 other\n\
                  alias of:N*T*Cmaker,panel panel_thin\n\
                  alias auxiliary:gpu_drm.power gpu_power\n\
                  alias auxiliary:gpiolib.shared gpio_shared\n",
            ),
            (
                "usr/lib/modules/7/kernel/gpu-drm.ko",
                b"\x7fELF\0maker,display\0",
            ),
            ("usr/lib/modules/7/kernel/gpio-shared.ko", b"\x7fELF\0"),
            ("usr/lib/modules/7/kernel/gpu-power.ko", b"\x7fELF\0"),
            ("usr/lib/modules/7/kernel/panel-thin.ko", b"\x7fELF\0"),
            ("usr/lib/firmware/maker/gpu.mbn.zst", b""),
            ("usr/lib/firmware/maker/sound.mbn.zst", b""),
            (
                "usr/lib/systemd/boot/hwids/aa64/tablet.json",
                br#"{"type": "devicetree", "compatible": "maker,tablet"}"#,
            ),
            (
                "usr/lib/systemd/boot/hwids/aa64/update.json",
                br#"{"type": "uefi-fw", "fwid": "maker,tablet-2"}"#,
            ),
        ] {
            let path = packages.path().join(path);
            fs::create_dir_all(path.parent().context("no parent")?)?;
            fs::write(path, content)?;
        }
        Ok(packages)
    }

    #[test]
    fn a_machine_is_covered_with_the_modules_of_all_it_depends_on() -> Result<()> {
        let blob = blob(b"maker,panel\0", b"maker,gpu\0", b"okay\0")?;
        let machines = Machines::read(packages(&blob)?.path(), &profiles()?)?;
        let [machine] = machines.complete.as_slice() else {
            bail!("{} machines", machines.complete.len());
        };
        assert_eq!(machine.missing, BTreeSet::new());
        assert!(modules(&machines).ends_with(
            "=\n        gpio-shared\n        gpu-drm\n        gpu-power\n        panel-thin\n"
        ));
        let report = report(&machines, &[]);
        assert!(report.contains("all four for 1 of them"));
        assert!(report.contains("| `maker,chip` | Tablet |\n"));
        Ok(())
    }

    #[test]
    fn a_machine_that_systemd_recognizes_gets_its_device_tree() -> Result<()> {
        let blob = blob(b"maker,panel\0", b"maker,gpu\0", b"okay\0")?;
        let packages = packages(&blob)?;
        let machines = Machines::read(packages.path(), &profiles()?)?;
        assert_eq!(firmware(&machines), "maker/gpu.mbn\nmaker/sound.mbn\n");
        assert!(report(&machines, &[]).contains("\n\nTablet.\n"));
        // Alone, or with another that has the same identifier, it cannot be chosen.
        assert!(trees(&machines).is_err());
        let boards = packages.path().join("boot/dtbs/maker");
        fs::copy(boards.join("tablet.dtb"), boards.join("twin.dtb"))?;
        assert!(trees(&Machines::read(packages.path(), &profiles()?)?).is_err());

        fs::remove_file(boards.join("twin.dtb"))?;
        fs::remove_file(
            packages
                .path()
                .join("usr/lib/systemd/boot/hwids/aa64/tablet.json"),
        )?;
        let machines = Machines::read(packages.path(), &profiles()?)?;
        assert_eq!(trees(&machines)?, "");
        assert_eq!(firmware(&machines), "");
        Ok(())
    }

    #[test]
    fn a_machine_that_lacks_something_is_not_covered() -> Result<()> {
        let blob = blob(b"other,panel\0", b"maker,gpu\0", b"okay\0")?;
        let packages = packages(&blob)?;
        let machines = Machines::read(packages.path(), &profiles()?)?;
        assert!(report(&machines, &[]).contains("all four for 0 of them"));
        assert!(report(&machines, &[]).contains("| `other,panel` | 1 |\n"));
        assert!(modules(&machines).ends_with("KernelInitrdModules=\n"));

        fs::remove_file(packages.path().join("usr/lib/firmware/maker/gpu.mbn.zst"))?;
        let machines = Machines::read(packages.path(), &profiles()?)?;
        let missing: Vec<_> = machines
            .complete
            .iter()
            .flat_map(|machine| &machine.missing)
            .collect();
        assert_eq!(missing, ["maker/gpu.mbn", "other,panel"]);
        Ok(())
    }

    #[test]
    fn a_machine_without_a_screen_or_with_an_old_gpu_is_left_out() -> Result<()> {
        for (gpu, panel, expected) in [
            (
                b"maker,gpu\0".as_slice(),
                b"disabled\0".as_slice(),
                LeftOut::Screen,
            ),
            (b"maker,gpu\0arm,mali-450\0", b"okay\0", LeftOut::OldGpu),
        ] {
            let blob = blob(b"maker,panel\0", gpu, panel)?;
            let kernel = Kernel::read(packages(&blob)?.path())?;
            let machine = Machine::read(
                &Tree::parse(&blob)?,
                Path::new("maker/tablet"),
                &kernel,
                &profiles()?,
            );
            assert_eq!(machine.err(), Some(expected));
        }
        Ok(())
    }

    /// The best sound card of a machine that has `card` and the parts it is made of: a sound
    /// interface with a driver, an amplifier with one, an HDMI output with one, and a codec
    /// without.
    fn sound_card(card: DeviceTreeNodeBuilder) -> Result<Option<Card>> {
        let mut tree = DeviceTree::new();
        let root = tree.find_node_mut("/").context("no root")?;
        for (name, compatible, phandle) in [
            ("i2s", b"maker,mmc\0".as_slice(), INTERFACE),
            ("amplifier", b"maker,usb\0", AMPLIFIER),
            ("hdmi", b"maker,panel-hdmi\0", HDMI),
            ("codec", b"other,codec\0", CODEC),
        ] {
            let part = [("compatible", compatible), ("phandle", phandle)];
            root.add_child(node(name, &part)?.build());
        }
        root.add_child(card.build());
        let blob = tree.to_dtb();
        let packages = packages(&blob)?;
        let modules = packages.path().join("usr/lib/modules/7");
        fs::write(
            modules.join("kernel/panel-thin.ko"),
            b"\x7fELF\0maker,panel-hdmi\0simple-audio-card\0",
        )?;
        fs::write(
            modules.join("modules.builtin.modinfo"),
            b"a.alias=of:N*T*Csimple-audio-card\0a.alias=of:N*T*Cmediatek,mt8183_mt6358_ts3a227_max98357\0",
        )?;
        let kernel = Kernel::read(packages.path())?;
        Ok(sound::best_card(
            &Tree::parse(&blob)?,
            &kernel,
            &profiles()?,
        ))
    }

    const INTERFACE: &[u8] = &[0, 0, 0, 1];
    const AMPLIFIER: &[u8] = &[0, 0, 0, 2];
    const HDMI: &[u8] = &[0, 0, 0, 3];
    const CODEC: &[u8] = &[0, 0, 0, 4];

    #[test]
    fn a_generic_sound_card_is_judged_by_its_parts_its_jack_and_its_profile() -> Result<()> {
        let routing = (
            "simple-audio-card,routing",
            b"Headphones\0HPOL\0".as_slice(),
        );
        let jack = ("simple-audio-card,hp-det-gpios", INTERFACE);
        for (name, codec, others, expected) in [
            (b"Card\0".as_slice(), AMPLIFIER, vec![jack], Sound::Switched),
            (b"Card\0", AMPLIFIER, vec![], Sound::NoJack),
            (b"Card\0", AMPLIFIER, vec![jack, routing], Sound::Switched),
            (b"Another\0", AMPLIFIER, vec![jack], Sound::NoProfile),
            (b"Card\0", CODEC, vec![jack], Sound::Incomplete),
            (b"Another\0", HDMI, vec![], Sound::Digital),
        ] {
            let mut properties = vec![
                ("compatible", b"simple-audio-card\0".as_slice()),
                ("simple-audio-card,name", name),
            ];
            properties.extend(others);
            let mut card = node("sound", &properties)?;
            for (end, part) in [("cpu", INTERFACE), ("codec", codec)] {
                let end = format!("simple-audio-card,{end}");
                card = card.child(node(&end, &[("sound-dai", part)])?.build());
            }
            let card = sound_card(card)?.context("no card")?;
            assert_eq!(card.sound, expected, "{card:?}");
            assert_eq!(card.driver, "simple-card");
        }
        Ok(())
    }

    #[test]
    fn a_sound_card_named_by_its_driver_has_the_profile_of_the_cut_name() -> Result<()> {
        let compatible = b"mediatek,mt8183_mt6358_ts3a227_max98357\0".as_slice();
        for (codec, expected) in [
            (vec![("mediatek,headset-codec", AMPLIFIER)], Sound::NoJack),
            (vec![], Sound::OneOutput),
        ] {
            let mut properties = vec![("compatible", compatible)];
            properties.extend(codec);
            let card = sound_card(node("sound", &properties)?)?.context("no card")?;
            assert_eq!(card.driver, "mt8183_mt6358_t");
            assert_eq!(card.name, "mt8183_mt6358_ts3a227_max98357");
            assert_eq!(card.sound, expected, "{card:?}");
        }
        assert_eq!(sound_card(node("other", &[])?)?, None);
        Ok(())
    }
}
