//! Test support: Game Boy games written for the tests in the machine code of its processor.

/// The address of a program in its cartridge.
const START: u16 = 0x0150;

/// The chip of a cartridge, by its code in the header.
#[derive(Clone, Copy, Debug)]
pub enum Board {
    /// None: the program alone.
    Rom = 0x00,
    /// MBC5: battery RAM alone.
    Mbc5 = 0x1B,
    /// MBC3 with its clock.
    Mbc3Clock = 0x10,
    /// HuC3, whose clock is of another kind.
    Huc3 = 0xFE,
}

/// The console a cartridge is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Console {
    Original,
    Color,
}

/// A 32 KiB cartridge whose program is at $0150, with 8 KiB of battery-backed RAM at $a000
/// unless its board has none. The place of the logo is left blank: SameBoy's boot ROMs do not
/// check it.
pub fn rom(program: &[u8], console: Console, board: Board) -> Vec<u8> {
    let [start_lo, start_hi] = START.to_le_bytes();
    let mut rom = vec![0; 0x8000];
    rom[0x100..0x104].copy_from_slice(&[0x00, 0xC3, start_lo, start_hi]); // nop; jp start
    rom[0x134..0x13F].copy_from_slice(b"BATHYN TEST");
    rom[0x143] = match console {
        Console::Original => 0x00,
        Console::Color => 0xC0,
    };
    rom[0x147] = board as u8;
    rom[0x149] = match board {
        Board::Rom => 0x00,
        Board::Mbc5 | Board::Mbc3Clock | Board::Huc3 => 0x02, // 8 KiB of RAM
    };
    rom[0x14D] = rom[0x134..0x14D]
        .iter()
        .fold(0u8, |sum, &byte| sum.wrapping_sub(byte).wrapping_sub(1));
    rom[usize::from(START)..][..program.len()].copy_from_slice(program);
    rom
}

/// A game that plays with another one over the cable: it answers each byte of the other with one
/// of its own, and from the first press of Start gives the clock itself.
pub fn linked_game() -> Vec<u8> {
    #[rustfmt::skip]
    let program = [
        &[0xF3][..],         // 150 di
        &[0x3E, 0x10],       // 151 ld a, $10
        &[0xE0, 0x00],       // 153 ldh [$ff00], a ; the four buttons
        &[0x06, 0x00],       // 155 ld b, 0
        &[0x0E, 0x80],       // 157 ld c, $80      ; waits for the clock of the other
        &[0x78],             // 159 next: ld a, b
        &[0xE0, 0x01],       // 15a ldh [$ff01], a
        &[0x79],             // 15c ld a, c
        &[0xE0, 0x02],       // 15d ldh [$ff02], a ; ready, or sends
        &[0xCB, 0x41],       // 15f wait: bit 0, c
        &[0x20, 0x0A],       // 161 jr nz, busy    ; it gives the clock already
        &[0xF0, 0x00],       // 163 ldh a, [$ff00]
        &[0xCB, 0x5F],       // 165 bit 3, a       ; Start
        &[0x20, 0x04],       // 167 jr nz, busy
        &[0x0E, 0x81],       // 169 ld c, $81
        &[0x18, 0xEC],       // 16b jr next
        &[0xF0, 0x02],       // 16d busy: ldh a, [$ff02]
        &[0x07],             // 16f rlca
        &[0x38, 0xED],       // 170 jr c, wait
        &[0x04],             // 172 inc b
        &[0x11, 0x00, 0x04], // 173 ld de, $0400   ; rests, for the other to be ready
        &[0x1B],             // 176 hold: dec de
        &[0x7A],             // 177 ld a, d
        &[0xB3],             // 178 or e
        &[0x20, 0xFB],       // 179 jr nz, hold
        &[0x18, 0xDC],       // 17b jr next
    ]
    .concat();
    rom(&program, Console::Original, Board::Rom)
}
