//! The consoles that a card or a drive can be prepared for.

use bathynomos_release::arch::Arch;
use bathynomos_release::files;

const GB: u64 = 1_000_000_000;
/// Where the H700 looks for its boot loader, as `image/arm64/h700/loaders/write.sh` tells.
const H700_LOADER_OFFSET: u64 = 256 * 1024;

/// What the other console starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Medium {
    /// Installs the system on the disk of the console.
    Drive,
    /// Holds the system itself, and stays in the console.
    Card,
}

/// A console, or one of those that share a name but not their screen.
#[derive(Debug, PartialEq, Eq)]
pub struct Machine {
    /// Its name in the files of a release.
    pub id: &'static str,
    /// None for a PC, whoever made it.
    pub maker: Option<&'static str>,
    /// As its maker writes it; none for any PC.
    pub model: Option<&'static str>,
    /// Whether its maker gave the same console another screen later, which only a card made
    /// for it lights.
    pub later_screen: bool,
    pub medium: Medium,
    /// The family of its image (ADR 0069).
    pub family: Option<&'static str>,
}

const PC: Machine = Machine {
    id: "pc",
    maker: None,
    model: None,
    later_screen: false,
    medium: Medium::Drive,
    family: None,
};

const fn h700(id: &'static str, model: &'static str, later_screen: bool) -> Machine {
    Machine {
        id,
        maker: Some("Anbernic"),
        model: Some(model),
        later_screen,
        medium: Medium::Card,
        family: Some("h700"),
    }
}

/// In the order in which the player chooses among them.
pub const MACHINES: [Machine; 20] = [
    PC,
    h700("rg28xx", "RG28XX", false),
    h700("rg34xx", "RG34XX", false),
    h700("rg34xx-sp", "RG34XX SP", false),
    h700("rg34xx-sp-v2", "RG34XX SP", true),
    h700("rg35xx-2024", "RG35XX 2024", false),
    h700("rg35xx-2024-rev6", "RG35XX 2024", true),
    h700("rg35xx-h", "RG35XX H", false),
    h700("rg35xx-h-rev6", "RG35XX H", true),
    h700("rg35xx-plus", "RG35XX Plus", false),
    h700("rg35xx-plus-rev6", "RG35XX Plus", true),
    h700("rg35xx-pro", "RG35XX Pro", false),
    h700("rg35xx-sp", "RG35XX SP", false),
    h700("rg35xx-sp-v2", "RG35XX SP", true),
    h700("rg40xx-h", "RG40XX H", false),
    h700("rg40xx-h-v2", "RG40XX H", true),
    h700("rg40xx-v", "RG40XX V", false),
    h700("rg40xx-v-v2", "RG40XX V", true),
    h700("rgcubexx", "RG CubeXX", false),
    h700("rg-sp", "RG SP", false),
];

/// A file of a release, and where it goes on the disk.
#[derive(Debug, PartialEq, Eq)]
pub struct Part {
    pub file: String,
    /// In bytes, for what is written over the image; none for the image, which starts the disk.
    pub offset: Option<u64>,
}

impl Machine {
    #[must_use]
    pub fn find(id: &str) -> Option<&'static Self> {
        MACHINES.iter().find(|machine| machine.id == id)
    }

    /// The smallest disk to prepare for it, in bytes. Sizes are sold in powers of two, and
    /// hold a little less.
    #[must_use]
    pub fn min_size(&self) -> u64 {
        match self.medium {
            Medium::Drive => 7 * GB,
            // Two systems of 8 GiB, and what is the player's.
            Medium::Card => 30 * GB,
        }
    }

    /// What is written for it, in order.
    #[must_use]
    pub fn parts(&self, version: &str) -> Vec<Part> {
        let Some(family) = self.family else {
            return vec![Part {
                file: files::medium_name(version, Arch::X86_64),
                offset: None,
            }];
        };
        vec![
            Part {
                file: files::card_name(family, version),
                offset: None,
            },
            Part {
                file: files::loader_name(family, version, self.id),
                offset: Some(H700_LOADER_OFFSET),
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_machine_with_a_boot_loader_is_offered() {
        let loaders = include_str!("../../../image/arm64/h700/loaders/machines");
        let built: BTreeSet<_> = loaders
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.split_ascii_whitespace().next())
            .collect();
        let offered: BTreeSet<_> = MACHINES
            .iter()
            .filter(|machine| machine.family == Some("h700"))
            .map(|machine| machine.id)
            .collect();
        assert_eq!(offered, built);
    }

    #[test]
    fn a_later_screen_follows_the_first_of_its_console() {
        for pair in MACHINES.windows(2) {
            if pair[1].later_screen {
                assert_eq!(pair[0].model, pair[1].model);
                assert!(!pair[0].later_screen);
            }
        }
    }
}
