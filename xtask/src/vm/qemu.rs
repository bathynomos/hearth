//! QEMU command line and UEFI firmware lookup.

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Result, bail};
use serde::Serialize;
use serde_json::json;

use super::ResultsDir;
use super::guest::{Credential, PAYLOAD_MOUNT_TAG, RESULTS_MOUNT_TAG};
use super::output::Output;
use super::twin::Dmi;
use super::{online, sound};
use crate::{run_command, video};
use bathynomos_release::arch::Arch;

/// QEMU's program for the machines of `arch`.
pub fn program(arch: Arch) -> &'static str {
    match arch {
        Arch::X86_64 => "qemu-system-x86_64",
        Arch::Arm64 => "qemu-system-aarch64",
    }
}

/// The 9p tag of the directory that the consoles of one network share.
pub const STEPS_MOUNT_TAG: &str = "bathynomos-steps";

/// The name of that directory on the host.
pub const STEPS: &str = "steps";

/// QMP device id of the virtio GPU, used for screen dumps.
pub const GPU_ID: &str = "gpu0";

/// Id of the console's disk, by which QMP reports its statistics.
pub const DISK_ID: &str = "disk0";

/// The EUI-64 of the NVMe disk. Any will do, but QEMU gives none by itself.
const NVME_EUI64: &str = "0x525400fffe000001";

/// The server on the network of the cable, as `tests/program` knows it.
const SERVER: &str = "10.0.2.100:80";
const GREETING: &str = "reached";
/// Where the server of the network gives its video to whoever connects.
const VIDEO_SERVER: &str = "10.0.2.100:81";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Accel {
    Kvm,
    Tcg,
}

impl Accel {
    /// KVM when `/dev/kvm` can be opened for reading and writing, TCG otherwise.
    pub fn detect() -> Self {
        let kvm = OpenOptions::new().read(true).write(true).open("/dev/kvm");
        if kvm.is_ok() { Self::Kvm } else { Self::Tcg }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Kvm => "kvm",
            Self::Tcg => "tcg",
        }
    }
}

/// A UEFI code image and its matching variable store template.
#[derive(Debug, PartialEq, Eq)]
pub struct Firmware {
    pub code: PathBuf,
    pub vars: PathBuf,
}

/// Names who added a key to the firmware's variables; any identifier will do.
const KEY_OWNER: &str = "35ed268f-e666-4cca-a57d-c572a709f18d";

/// Known locations of OVMF built with Secure Boot: Arch Linux, Debian/Ubuntu, Fedora.
const X86_64_FIRMWARE: &[(&str, &str)] = &[
    (
        "/usr/share/edk2/x64/OVMF_CODE.secboot.4m.fd",
        "/usr/share/edk2/x64/OVMF_VARS.4m.fd",
    ),
    (
        "/usr/share/OVMF/OVMF_CODE_4M.secboot.fd",
        "/usr/share/OVMF/OVMF_VARS_4M.fd",
    ),
    (
        "/usr/share/edk2/ovmf/OVMF_CODE.secboot.fd",
        "/usr/share/edk2/ovmf/OVMF_VARS.fd",
    ),
];

/// The same firmware for ARM, where Arch Linux and Debian/Ubuntu put it. Arch Linux builds
/// it without Secure Boot: it starts a kernel image whatever its signature.
const ARM64_FIRMWARE: &[(&str, &str)] = &[(
    "/usr/share/AAVMF/AAVMF_CODE.fd",
    "/usr/share/AAVMF/AAVMF_VARS.fd",
)];

/// Size of each of the two flash memories of QEMU's ARM machine.
pub const ARM64_FLASH_SIZE: u64 = 64 * 1024 * 1024;

impl Firmware {
    /// Uses `BATHYNOMOS_OVMF_CODE` and `BATHYNOMOS_OVMF_VARS` if set, else the first installed pair.
    pub fn find(arch: Arch) -> Result<Self> {
        let code = std::env::var_os("BATHYNOMOS_OVMF_CODE");
        let vars = std::env::var_os("BATHYNOMOS_OVMF_VARS");
        match (code, vars) {
            (Some(code), Some(vars)) => Ok(Self {
                code: code.into(),
                vars: vars.into(),
            }),
            (None, None) => match arch {
                Arch::X86_64 => X86_64_FIRMWARE,
                Arch::Arm64 => ARM64_FIRMWARE,
            }
            .iter()
            .map(|(code, vars)| Self {
                code: code.into(),
                vars: vars.into(),
            })
            .find(|firmware| firmware.code.is_file() && firmware.vars.is_file())
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "no UEFI firmware found; install it or set BATHYNOMOS_OVMF_CODE and \
                         BATHYNOMOS_OVMF_VARS"
                )
            }),
            _ => bail!("BATHYNOMOS_OVMF_CODE and BATHYNOMOS_OVMF_VARS must be set together"),
        }
    }

    /// Writes to `vars` a variable store with which the firmware starts only what
    /// `certificate` signed.
    pub fn trust(&self, certificate: &Path, vars: &Path) -> Result<()> {
        let mut command = Command::new("virt-fw-vars");
        command
            .args(["--loglevel", "warning", "--secure-boot", "--input"])
            .arg(&self.vars)
            .arg("--output")
            .arg(vars);
        for variable in ["--set-pk", "--add-kek", "--add-db"] {
            command.args([variable, KEY_OWNER]).arg(certificate);
        }
        run_command(&mut command)
    }
}

/// The network card of a console that shares a network, whose cable QMP can unplug.
pub const SHARED_NETWORK_CARD: &str = "shared-network-card";

/// A network of several consoles, which leads nowhere else. The first one's QEMU has the server
/// that gives the addresses, and leads the others to each other.
pub struct SharedNetwork {
    /// The number of this console, from 1.
    pub console: u32,
    pub consoles: u32,
    /// Holds the socket of each cable, and [`STEPS`].
    pub directory: PathBuf,
}

impl SharedNetwork {
    /// The cable between the first console and `other`.
    fn cable(&self, other: u32) -> PathBuf {
        self.directory.join(format!("cable-{other}.sock"))
    }

    /// The `-netdev` options, of which `cable` is that of the network card.
    fn netdevs(&self) -> Vec<String> {
        let cable = |other: u32, is_server: &str| {
            let path = escape(&self.cable(other).display().to_string());
            format!("stream,server={is_server},addr.type=unix,addr.path={path}")
        };
        if self.console > 1 {
            return vec![format!(
                "{},reconnect-ms=1000,id=cable",
                cable(self.console, "off")
            )];
        }
        let mut netdevs = vec![
            "user,id=addresses,restrict=on".to_owned(),
            "hubport,id=addresses-port,hubid=0,netdev=addresses".to_owned(),
        ];
        for other in 2..=self.consoles {
            netdevs.push(format!("{},id=cable{other}", cable(other, "on")));
            netdevs.push(format!(
                "hubport,id=cable{other}-port,hubid=0,netdev=cable{other}"
            ));
        }
        netdevs.push("hubport,id=cable,hubid=0".to_owned());
        netdevs
    }
}

/// Everything that varies between VM runs.
pub struct Config<'a> {
    pub arch: Arch,
    pub accel: Accel,
    /// CPU model and properties of the machine. By default the host's with KVM; without, all
    /// that QEMU emulates, or for ARM the oldest processor that the image supports (ADR 0050).
    pub cpu_model: Option<&'a str>,
    pub memory_mib: u32,
    pub cpus: u32,
    pub firmware_code: &'a Path,
    pub results: &'a ResultsDir,
    /// Directory shared read-only with the guest as its test payload.
    pub payload: Option<&'a Path>,
    /// Whether the console's disk is an NVMe one, with an EUI-64 as most have.
    pub nvme: bool,
    /// Disk image plugged in as a removable USB drive.
    pub usb_drive: Option<&'a Path>,
    /// Socket of an emulated Bluetooth adapter, plugged in behind a USB serial converter.
    pub bluetooth: Option<&'a Path>,
    /// Whether a cable leads to a network, which goes no further than its own addresses, with a
    /// server that says [`GREETING`] on [`SERVER`].
    pub cable: bool,
    /// What answers on that network in place of a server of the internet: a command, run
    /// for each connection.
    pub server: Option<&'a str>,
    /// The network that it shares with the other consoles of the scenario.
    pub shared: Option<&'a SharedNetwork>,
    /// Whether the machine has a keyboard.
    pub keyboard: bool,
    pub touch_screen: bool,
    pub dmi: Option<&'a Dmi>,
    pub guest_cid: u32,
    pub outputs: &'a [Output],
    /// Whether the driver of the graphics card is one that the initrd lacks.
    pub late_graphics: bool,
    pub credentials: &'a [Credential],
    pub kernel_cmdline: &'a str,
    /// Index of the output that is unplugged and plugged in again.
    pub television: Option<usize>,
    /// Whether the outputs are filmed, on a QMP socket of their own.
    pub films: bool,
    /// Whether the guest may restart; otherwise a restart ends QEMU.
    pub restarts: bool,
    /// Whether the guest sleeps.
    pub sleeps: bool,
}

/// A directory of the host that the guest mounts.
struct Share<'a> {
    id: &'static str,
    path: &'a Path,
    mount_tag: &'static str,
    readonly: bool,
    /// The slot of the machine that the port in front of it stands for.
    chassis: u8,
}

impl Share<'_> {
    /// Linux resets the devices of a virtual machine when it sleeps, and its 9p driver does not
    /// follow. It leaves alone a device that says it keeps its state, which only one behind a PCI
    /// Express port can.
    fn options(&self, sleeps: bool) -> Vec<(&'static str, String)> {
        let Self {
            id,
            mount_tag,
            chassis,
            ..
        } = self;
        let mut directory = format!(
            "local,id={id},path={},security_model=none",
            escape(&self.path.display().to_string())
        );
        if self.readonly {
            directory += ",readonly=on";
        }
        let mut device = format!("virtio-9p-pci,fsdev={id},mount_tag={mount_tag}");
        let mut options = vec![("-fsdev", directory)];
        if sleeps {
            options.push((
                "-device",
                format!("pcie-root-port,id={id}-port,chassis={chassis}"),
            ));
            device += &format!(",bus={id}-port,x-pcie-pm-no-soft-reset=on");
        }
        options.push(("-device", device));
        options
    }
}

/// Arguments for [`program`], without its name.
pub fn args(config: &Config<'_>) -> Vec<String> {
    let results = config.results;
    let cpu = match (config.cpu_model, config.accel, config.arch) {
        (Some(model), _, _) => model,
        (None, Accel::Kvm, _) => "host",
        (None, Accel::Tcg, Arch::X86_64) => "max",
        (None, Accel::Tcg, Arch::Arm64) => "cortex-a53",
    };
    // The keyboard of a PC is on its PS/2 port.
    let machine = match (config.arch, config.keyboard) {
        (Arch::X86_64, true) => "q35,smm=on",
        (Arch::X86_64, false) => "q35,smm=on,i8042=off",
        (Arch::Arm64, _) => "virt",
    };
    let mut args: Vec<String> = [
        "-machine",
        machine,
        "-accel",
        config.accel.name(),
        "-cpu",
        cpu,
    ]
    .map(String::from)
    .into();
    if config.restarts {
        let log = results.resets_log().display().to_string();
        args.extend([
            "-d".to_owned(),
            "cpu_reset".to_owned(),
            "-D".to_owned(),
            log,
        ]);
    } else {
        // A guest restart ends QEMU like a power-off, so that it is seen.
        args.push("-no-reboot".to_owned());
    }
    let mut push = |option: &str, value: String| {
        args.push(option.to_owned());
        args.push(value);
    };
    if config.arch == Arch::X86_64 {
        // Only the firmware may write its variables, which hold the keys it trusts.
        push(
            "-global",
            "driver=cfi.pflash01,property=secure,value=on".to_owned(),
        );
        // OVMF asks for the machine's sleep to RAM to be off for that, though it starts and wakes
        // with it.
        if !config.sleeps {
            push("-global", "ICH9-LPC.disable_s3=1".to_owned());
        }
    }
    push("-m", config.memory_mib.to_string());
    push("-smp", config.cpus.to_string());
    push(
        "-drive",
        format!(
            "if=pflash,format=raw,unit=0,readonly=on,file={}",
            escape(&config.firmware_code.display().to_string())
        ),
    );
    push(
        "-drive",
        format!(
            "if=pflash,format=raw,unit=1,file={}",
            escape(&results.vars().display().to_string())
        ),
    );
    push(
        "-drive",
        format!(
            "if=none,id={DISK_ID},format=qcow2,file={}",
            escape(&results.disk().display().to_string())
        ),
    );
    // The firmware starts the internal disk, and a USB drive only if the disk cannot start.
    if config.nvme {
        push(
            "-device",
            "nvme,id=nvme,serial=disk0,bootindex=0".to_owned(),
        );
        push(
            "-device",
            format!("nvme-ns,bus=nvme,drive={DISK_ID},eui64={NVME_EUI64}"),
        );
    } else {
        push(
            "-device",
            format!("virtio-blk-pci,drive={DISK_ID},bootindex=0"),
        );
    }
    push("-vga", "none".to_owned());
    let gpu = if config.late_graphics {
        standard_vga(config.outputs)
    } else {
        gpu_device(config.arch, config.outputs)
    };
    push("-device", gpu);
    push("-display", "none".to_owned());
    if let Some(head) = config.television {
        push(
            "-vnc",
            format!(
                "unix:{},display={GPU_ID},head={head}",
                escape(&results.television_socket().display().to_string())
            ),
        );
    }
    if config.touch_screen {
        push("-device", "virtio-multitouch-pci".to_owned());
    }
    push("-nic", "none".to_owned());
    if config.cable {
        let video = video::written(video::SERVER);
        let mut network = format!(
            "user,id=cable,restrict=on,guestfwd=tcp:{SERVER}-cmd:echo {GREETING},\
             guestfwd=tcp:{VIDEO_SERVER}-cmd:echo {video}"
        );
        if let Some(command) = config.server {
            let address = online::ADDRESS;
            network += &format!(",guestfwd=tcp:{address}:443-cmd:{}", escape(command));
        }
        push("-netdev", network);
        push("-device", "virtio-net-pci,netdev=cable,romfile=".to_owned());
    }
    if let Some(network) = config.shared {
        for netdev in network.netdevs() {
            push("-netdev", netdev);
        }
        let console = network.console;
        push(
            "-device",
            format!(
                "virtio-net-pci,id={SHARED_NETWORK_CARD},netdev=cable,\
                 mac=52:54:00:00:00:{console:02x},romfile="
            ),
        );
        push(
            "-virtfs",
            format!(
                "local,path={},mount_tag={STEPS_MOUNT_TAG},security_model=none,id=steps",
                escape(&network.directory.join(STEPS).display().to_string())
            ),
        );
    }
    push(
        "-audiodev",
        format!(
            "wav,id=audio0,path={},out.frequency={},out.channels={}",
            escape(&results.sound().display().to_string()),
            sound::SAMPLE_RATE,
            sound::CHANNELS
        ),
    );
    // On QEMU's PCI sound cards PipeWire needs a margin that it adds in virtual machines only.
    // A twin does not look like one, and a third of the sound was silent; USB cards play
    // without gaps.
    push("-device", "qemu-xhci,id=usb".to_owned());
    push("-device", "usb-audio,bus=usb.0,audiodev=audio0".to_owned());
    if config.arch == Arch::Arm64 && config.keyboard {
        push("-device", "virtio-keyboard-pci".to_owned());
    }
    push(
        "-device",
        format!("vhost-vsock-pci,guest-cid={}", config.guest_cid),
    );
    push(
        "-chardev",
        format!(
            "file,id=serial0,path={}",
            escape(&results.serial_log().display().to_string())
        ),
    );
    push("-serial", "chardev:serial0".to_owned());
    if let Some(adapter) = config.bluetooth {
        push(
            "-chardev",
            format!(
                "socket,id=bluetooth,path={}",
                escape(&adapter.display().to_string())
            ),
        );
        // Not a serial port of the machine: it takes one byte at a time from the guest's
        // processor, and the sound for headphones then holds up the kernel's other work there,
        // frames included.
        push(
            "-device",
            "usb-serial,bus=usb.0,chardev=bluetooth".to_owned(),
        );
    }
    push(
        "-qmp",
        format!(
            "unix:{},server=on,wait=off",
            escape(&results.qmp_socket().display().to_string())
        ),
    );
    if config.films {
        push(
            "-qmp",
            format!(
                "unix:{},server=on,wait=off",
                escape(&results.film_socket().display().to_string())
            ),
        );
    }
    let results_share = Share {
        id: "results",
        path: &results.guest(),
        mount_tag: RESULTS_MOUNT_TAG,
        readonly: false,
        chassis: 1,
    };
    let payload_share = config.payload.map(|path| Share {
        id: "payload",
        path,
        mount_tag: PAYLOAD_MOUNT_TAG,
        readonly: true,
        chassis: 2,
    });
    for share in [Some(results_share), payload_share].into_iter().flatten() {
        for (option, value) in share.options(config.sleeps) {
            push(option, value);
        }
    }
    if let Some(drive) = config.usb_drive {
        push(
            "-drive",
            format!(
                "if=none,id=usb-drive,format=raw,file={}",
                escape(&drive.display().to_string())
            ),
        );
        push(
            "-device",
            "usb-storage,bus=usb.0,drive=usb-drive,removable=on,bootindex=1".to_owned(),
        );
    }
    if let Some(dmi) = config.dmi {
        push(
            "-smbios",
            format!(
                "type=1,manufacturer={},product={},version={}",
                escape(&dmi.sys_vendor),
                escape(&dmi.product_name),
                escape(&dmi.product_version)
            ),
        );
        push(
            "-smbios",
            format!(
                "type=2,manufacturer={},product={}",
                escape(&dmi.board_vendor),
                escape(&dmi.board_name)
            ),
        );
    }
    for credential in config.credentials {
        push(
            "-smbios",
            format!("type=11,value={}", escape(&credential.smbios_value())),
        );
    }
    push(
        "-smbios",
        format!(
            "type=11,value=io.systemd.stub.kernel-cmdline-extra={}",
            escape(config.kernel_cmdline)
        ),
    );
    args
}

/// The virtio GPU as a JSON `-device` value, with every output enabled at its mode.
///
/// The output `name` only sets the EDID monitor name (at most 12 characters); the guest
/// kernel names the connectors `Virtual-1`, `Virtual-2`, ... in this order.
fn gpu_device(arch: Arch, outputs: &[Output]) -> String {
    let heads: Vec<_> = outputs
        .iter()
        .enumerate()
        .map(|(index, output)| {
            json!({
                "name": format!("bathynomos-{}", index + 1),
                "xres": output.mode.width,
                "yres": output.mode.height,
            })
        })
        .collect();
    json!({
        "driver": match arch {
            Arch::X86_64 => "virtio-vga",
            Arch::Arm64 => "virtio-gpu-pci",
        },
        "id": GPU_ID,
        "max_outputs": outputs.len(),
        "outputs": heads,
    })
    .to_string()
}

/// The standard card of QEMU at the mode of the first output, the only one it has. Its driver,
/// `bochs`, is not in the initrd.
fn standard_vga(outputs: &[Output]) -> String {
    let mode = outputs.first().map(|output| output.mode);
    json!({
        "driver": "VGA",
        "id": GPU_ID,
        "xres": mode.map(|mode| mode.width),
        "yres": mode.map(|mode| mode.height),
    })
    .to_string()
}

/// Escapes a value for a comma-separated QEMU option list.
fn escape(value: &str) -> String {
    value.replace(',', ",,")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::output::parse;

    fn option_values<'a>(args: &'a [String], option: &str) -> Vec<&'a str> {
        args.windows(2)
            .filter(|pair| pair[0] == option)
            .map(|pair| pair[1].as_str())
            .collect()
    }

    #[test]
    fn builds_kvm_command_line() {
        let results = ResultsDir::new("/out/vm/boot".into());
        let outputs = [
            parse("Virtual-1=800x1280:right_side_up"),
            parse("Virtual-2=1920x1080"),
        ];
        let dmi = Dmi {
            sys_vendor: "Valve".to_owned(),
            product_name: "Jupiter".to_owned(),
            product_version: "1".to_owned(),
            board_vendor: "Valve, Inc.".to_owned(),
            board_name: "Jupiter".to_owned(),
        };
        let credentials = [Credential {
            name: "tmpfiles.extra".to_owned(),
            value: "d /run/x 0755 root root -\n".to_owned(),
        }];
        let args = args(&Config {
            arch: Arch::X86_64,
            accel: Accel::Kvm,
            cpu_model: None,
            memory_mib: 2048,
            cpus: 2,
            firmware_code: Path::new("/fw/OVMF_CODE.fd"),
            results: &results,
            payload: Some(Path::new("/out/payload")),
            nvme: false,
            usb_drive: None,
            bluetooth: None,
            cable: false,
            server: None,
            shared: None,
            keyboard: true,
            touch_screen: true,
            dmi: Some(&dmi),
            guest_cid: 1234,
            outputs: &outputs,
            late_graphics: false,
            credentials: &credentials,
            kernel_cmdline: "console=ttyS0 video=Virtual-1:panel_orientation=right_side_up",
            television: Some(1),
            films: true,
            restarts: false,
            sleeps: false,
        });

        assert_eq!(
            args[..7],
            [
                "-machine",
                "q35,smm=on",
                "-accel",
                "kvm",
                "-cpu",
                "host",
                "-no-reboot"
            ]
        );
        assert_eq!(option_values(&args, "-m"), ["2048"]);
        assert_eq!(option_values(&args, "-smp"), ["2"]);
        assert_eq!(
            option_values(&args, "-drive"),
            [
                "if=pflash,format=raw,unit=0,readonly=on,file=/fw/OVMF_CODE.fd",
                "if=pflash,format=raw,unit=1,file=/out/vm/boot/firmware-vars.fd",
                "if=none,id=disk0,format=qcow2,file=/out/vm/boot/disk.qcow2",
            ]
        );
        assert_eq!(
            option_values(&args, "-device"),
            [
                "virtio-blk-pci,drive=disk0,bootindex=0",
                r#"{"driver":"virtio-vga","id":"gpu0","max_outputs":2,"outputs":[{"name":"bathynomos-1","xres":800,"yres":1280},{"name":"bathynomos-2","xres":1920,"yres":1080}]}"#,
                "virtio-multitouch-pci",
                "qemu-xhci,id=usb",
                "usb-audio,bus=usb.0,audiodev=audio0",
                "vhost-vsock-pci,guest-cid=1234",
                "virtio-9p-pci,fsdev=results,mount_tag=bathynomos-results",
                "virtio-9p-pci,fsdev=payload,mount_tag=bathynomos-payload",
            ]
        );
        assert_eq!(option_values(&args, "-vga"), ["none"]);
        assert_eq!(option_values(&args, "-display"), ["none"]);
        assert_eq!(option_values(&args, "-nic"), ["none"]);
        assert_eq!(
            option_values(&args, "-audiodev"),
            ["wav,id=audio0,path=/out/vm/boot/sound.wav,out.frequency=48000,out.channels=1"]
        );
        assert_eq!(
            option_values(&args, "-chardev"),
            ["file,id=serial0,path=/out/vm/boot/serial.log"]
        );
        assert_eq!(option_values(&args, "-serial"), ["chardev:serial0"]);
        assert_eq!(
            option_values(&args, "-qmp"),
            [
                "unix:/out/vm/boot/qmp.sock,server=on,wait=off",
                "unix:/out/vm/boot/film.sock,server=on,wait=off",
            ]
        );
        assert_eq!(
            option_values(&args, "-vnc"),
            ["unix:/out/vm/boot/television.sock,display=gpu0,head=1"]
        );
        assert_eq!(
            option_values(&args, "-fsdev"),
            [
                "local,id=results,path=/out/vm/boot/guest,security_model=none",
                "local,id=payload,path=/out/payload,security_model=none,readonly=on",
            ]
        );
        assert_eq!(
            option_values(&args, "-smbios"),
            [
                "type=1,manufacturer=Valve,product=Jupiter,version=1",
                "type=2,manufacturer=Valve,, Inc.,product=Jupiter",
                "type=11,value=io.systemd.credential.binary:tmpfiles.extra=\
                 ZCAvcnVuL3ggMDc1NSByb290IHJvb3QgLQo=",
                "type=11,value=io.systemd.stub.kernel-cmdline-extra=\
                 console=ttyS0 video=Virtual-1:panel_orientation=right_side_up",
            ]
        );
    }

    #[test]
    fn tcg_uses_max_cpu_model() {
        let results = ResultsDir::new("/r".into());
        let args = args(&Config {
            arch: Arch::X86_64,
            accel: Accel::Tcg,
            cpu_model: None,
            memory_mib: 1024,
            cpus: 1,
            firmware_code: Path::new("/fw"),
            results: &results,
            payload: None,
            nvme: false,
            usb_drive: None,
            bluetooth: Some(Path::new("/r/bluetooth.sock")),
            cable: true,
            server: Some("serve '/a,b'"),
            shared: None,
            keyboard: true,
            touch_screen: false,
            dmi: None,
            guest_cid: 3,
            outputs: &[parse("Virtual-1=1280x800")],
            late_graphics: false,
            credentials: &[],
            kernel_cmdline: "",
            television: None,
            films: false,
            restarts: true,
            sleeps: true,
        });
        assert_eq!(
            args[..6],
            ["-machine", "q35,smm=on", "-accel", "tcg", "-cpu", "max"]
        );
        assert!(!args.iter().any(|arg| arg == "-no-reboot"));
        assert_eq!(
            option_values(&args, "-global"),
            ["driver=cfi.pflash01,property=secure,value=on"]
        );
        assert_eq!(option_values(&args, "-d"), ["cpu_reset"]);
        assert_eq!(
            option_values(&args, "-netdev"),
            [
                "user,id=cable,restrict=on,guestfwd=tcp:10.0.2.100:80-cmd:echo reached,\
                 guestfwd=tcp:10.0.2.100:81-cmd:echo 00ff00 ff00ff 0000ff,guestfwd=tcp:10.0.2.100:443-cmd:serve '/a,,b'"
            ]
        );
        assert_eq!(
            option_values(&args, "-device"),
            [
                "virtio-blk-pci,drive=disk0,bootindex=0",
                r#"{"driver":"virtio-vga","id":"gpu0","max_outputs":1,"outputs":[{"name":"bathynomos-1","xres":1280,"yres":800}]}"#,
                "virtio-net-pci,netdev=cable,romfile=",
                "qemu-xhci,id=usb",
                "usb-audio,bus=usb.0,audiodev=audio0",
                "vhost-vsock-pci,guest-cid=3",
                "usb-serial,bus=usb.0,chardev=bluetooth",
                "pcie-root-port,id=results-port,chassis=1",
                "virtio-9p-pci,fsdev=results,mount_tag=bathynomos-results,bus=results-port,\
                 x-pcie-pm-no-soft-reset=on",
            ]
        );
        assert_eq!(
            option_values(&args, "-chardev"),
            [
                "file,id=serial0,path=/r/serial.log",
                "socket,id=bluetooth,path=/r/bluetooth.sock",
            ]
        );
        assert!(
            option_values(&args, "-smbios")
                .iter()
                .all(|value| value.starts_with("type=11,"))
        );
    }

    #[test]
    fn an_arm_machine_has_no_part_of_a_pc() {
        let results = ResultsDir::new("/r".into());
        let args = args(&Config {
            arch: Arch::Arm64,
            accel: Accel::Tcg,
            cpu_model: None,
            memory_mib: 1024,
            cpus: 1,
            firmware_code: Path::new("/fw"),
            results: &results,
            payload: None,
            nvme: false,
            usb_drive: None,
            bluetooth: None,
            cable: false,
            server: None,
            shared: None,
            keyboard: true,
            touch_screen: false,
            dmi: None,
            guest_cid: 3,
            outputs: &[parse("Virtual-1=1280x800")],
            late_graphics: false,
            credentials: &[],
            kernel_cmdline: "",
            television: None,
            films: false,
            restarts: false,
            sleeps: false,
        });
        assert_eq!(
            args[..6],
            ["-machine", "virt", "-accel", "tcg", "-cpu", "cortex-a53"]
        );
        assert!(option_values(&args, "-global").is_empty());
        assert_eq!(
            option_values(&args, "-device"),
            [
                "virtio-blk-pci,drive=disk0,bootindex=0",
                r#"{"driver":"virtio-gpu-pci","id":"gpu0","max_outputs":1,"outputs":[{"name":"bathynomos-1","xres":1280,"yres":800}]}"#,
                "qemu-xhci,id=usb",
                "usb-audio,bus=usb.0,audiodev=audio0",
                "virtio-keyboard-pci",
                "vhost-vsock-pci,guest-cid=3",
                "virtio-9p-pci,fsdev=results,mount_tag=bathynomos-results",
            ]
        );
    }

    /// QEMU gives the firmware no place for a namespace, only for its controller.
    #[test]
    fn the_firmware_starts_an_nvme_disk_by_its_controller() {
        let results = ResultsDir::new("/r".into());
        let args = args(&Config {
            arch: Arch::X86_64,
            accel: Accel::Tcg,
            cpu_model: None,
            memory_mib: 1024,
            cpus: 1,
            firmware_code: Path::new("/fw"),
            results: &results,
            payload: None,
            nvme: true,
            usb_drive: None,
            bluetooth: None,
            cable: false,
            server: None,
            shared: None,
            keyboard: false,
            touch_screen: false,
            dmi: None,
            guest_cid: 3,
            outputs: &[parse("Virtual-1=1280x800")],
            late_graphics: false,
            credentials: &[],
            kernel_cmdline: "",
            television: None,
            films: false,
            restarts: false,
            sleeps: false,
        });
        assert_eq!(
            option_values(&args, "-device")[..2],
            [
                "nvme,id=nvme,serial=disk0,bootindex=0",
                "nvme-ns,bus=nvme,drive=disk0,eui64=0x525400fffe000001",
            ]
        );
    }

    #[test]
    fn the_first_console_of_a_network_leads_the_others_to_each_other() {
        let netdevs = |console| {
            SharedNetwork {
                console,
                consoles: 3,
                directory: "/n".into(),
            }
            .netdevs()
        };
        assert_eq!(
            netdevs(1),
            [
                "user,id=addresses,restrict=on",
                "hubport,id=addresses-port,hubid=0,netdev=addresses",
                "stream,server=on,addr.type=unix,addr.path=/n/cable-2.sock,id=cable2",
                "hubport,id=cable2-port,hubid=0,netdev=cable2",
                "stream,server=on,addr.type=unix,addr.path=/n/cable-3.sock,id=cable3",
                "hubport,id=cable3-port,hubid=0,netdev=cable3",
                "hubport,id=cable,hubid=0",
            ]
        );
        assert_eq!(
            netdevs(3),
            [
                "stream,server=off,addr.type=unix,addr.path=/n/cable-3.sock,reconnect-ms=1000,id=cable"
            ]
        );
    }

    #[test]
    fn commas_are_doubled() {
        assert_eq!(escape("a,b,,c"), "a,,b,,,,c");
    }
}
