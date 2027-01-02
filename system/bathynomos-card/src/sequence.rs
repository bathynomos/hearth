//! The number that the kernel gives each disk that comes.
#![allow(unsafe_code)]

use std::fs::File;
use std::io;

use rustix::ioctl::{Getter, Opcode, ioctl, opcode};

/// What the kernel counts `disk` as now: another card in its reader changes it.
pub fn of(disk: &File) -> io::Result<u64> {
    const BLKGETDISKSEQ: Opcode = opcode::read::<u64>(0x12, 128);
    // SAFETY: `BLKGETDISKSEQ` writes a `u64`, and every value of it is valid.
    Ok(unsafe { ioctl(disk, Getter::<BLKGETDISKSEQ, u64>::new())? })
}
