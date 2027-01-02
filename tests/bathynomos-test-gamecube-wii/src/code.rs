//! The machine code of the test game, for the PowerPC of both consoles.

/// The program. It keeps the address of its data in r31, that of the pipe to the graphics
/// processor in r29, the line that the screen was at in r28, the file it opened last in r27,
/// the Bluetooth of a Wii in r26 and the colour of the top of the picture in r25. While it
/// looks for a Wii Remote, r18 is the request it sent last, r15 the next one, r17 how many are
/// left, and r16 the place of the player among what the Remotes tell.
#[rustfmt::skip]
pub const GAME: [u32; 328] = [
    0x3FE0_C002, // 000 start: lis 31,0xC002                ; the data, not cached
    0x3FA0_CC01, // 004 lis 29,0xCC01
    0x3BBD_8000, // 008 addi 29,29,-0x8000                  ; the write gather pipe
    0x3C60_0C01, // 00c lis 3,0x0C01
    0x3863_8000, // 010 addi 3,3,-0x8000
    0x7C79_E3A6, // 014 mtspr 921,3
    0x3B80_0000, // 018 li 28,0
    0x3B40_0000, // 01c li 26,0
    0x3BDF_0600, // 020 addi 30,31,0x600                    ; the registers
    0x809E_0000, // 024 set: lwz 4,0(30)
    0x80BE_0004, // 028 lwz 5,4(30)
    0x3BDE_0008, // 02c addi 30,30,8
    0x2C04_0000, // 030 cmpwi 4,0
    0x4182_001C, // 034 beq saves
    0x7080_0001, // 038 andi. 0,4,1
    0x4182_000C, // 03c beq word
    0xB0A4_FFFF, // 040 sth 5,-1(4)                         ; an odd address stands for half a word
    0x4BFF_FFE0, // 044 b set
    0x90A4_0000, // 048 word: stw 5,0(4)
    0x4BFF_FFD8, // 04c b set
    0x801F_0000, // 050 saves: lwz 0,0(31)
    0x2C00_0000, // 054 cmpwi 0,0
    0x4082_005C, // 058 bne nand
    0x387F_0020, // 05c addi 3,31,0x20                      ; GameCube: the first bytes of the save's block
    0x3880_0009, // 060 li 4,9
    0x4800_0291, // 064 bl card
    0x3800_0031, // 068 li 0,0x31                           ; four bytes come back
    0x9006_680C, // 06c stw 0,0x680C(6)
    0x8066_6810, // 070 lwz 3,0x6810(6)
    0x3800_0000, // 074 li 0,0
    0x9006_6800, // 078 stw 0,0x6800(6)
    0x4800_01FD, // 07c bl known
    0x4182_0070, // 080 beq ready
    0x3BDF_0040, // 084 addi 30,31,0x40
    0x3B60_0007, // 088 li 27,7
    0x7FC3_F378, // 08c page: mr 3,30
    0x3880_0085, // 090 li 4,133
    0x4800_0261, // 094 bl card
    0x3800_0000, // 098 li 0,0
    0x9006_6800, // 09c stw 0,0x6800(6)
    0x4800_0231, // 0a0 bl field
    0x3BDE_0088, // 0a4 addi 30,30,136
    0x377B_FFFF, // 0a8 addic. 27,27,-1
    0x4082_FFE0, // 0ac bne page
    0x4800_0040, // 0b0 b ready
    0x3BDF_0300, // 0b4 nand: addi 30,31,0x300              ; Wii: the same with a file of the console's memory
    0x4800_0279, // 0b8 bl requests
    0x807F_0010, // 0bc lwz 3,0x10(31)
    0x4800_01B9, // 0c0 bl known
    0x4182_000C, // 0c4 beq remotes
    0x3BDF_3C00, // 0c8 addi 30,31,0x3C00
    0x4800_0265, // 0cc bl requests
    0x3BDF_0440, // 0d0 remotes: addi 30,31,0x440
    0x4800_025D, // 0d4 bl requests
    0x7F7A_DB78, // 0d8 mr 26,27
    0x3BDF_1200, // 0dc addi 30,31,0x1200
    0x4800_0251, // 0e0 bl requests
    0x3A5F_1200, // 0e4 addi 18,31,0x1200                   ; any request that was answered
    0x3A20_0000, // 0e8 li 17,0
    0x3A00_0000, // 0ec li 16,0
    0x3BDF_0900, // 0f0 ready: addi 30,31,0x900
    0x4800_0371, // 0f4 bl speak
    0x801F_0000, // 0f8 frame: lwz 0,0(31)
    0x2C00_0000, // 0fc cmpwi 0,0
    0x4082_00A4, // 100 bne join
    0x3C80_CC00, // 104 lis 4,0xCC00                        ; GameCube: the controllers
    0x38BF_0500, // 108 addi 5,31,0x500
    0x3800_0004, // 10c li 0,4
    0x7C09_03A6, // 110 mtctr 0
    0x8064_6404, // 114 pad: lwz 3,0x6404(4)
    0x9065_0000, // 118 stw 3,0(5)
    0x8064_6408, // 11c lwz 3,0x6408(4)
    0x9065_0004, // 120 stw 3,4(5)
    0x3884_000C, // 124 addi 4,4,12
    0x38A5_0018, // 128 addi 5,5,24
    0x4200_FFE8, // 12c bdnz pad
    0x3C80_CC00, // 130 lis 4,0xCC00                        ; and the number of the disc, once the last reading ends
    0x8004_601C, // 134 lwz 0,0x601C(4)
    0x7000_0001, // 138 andi. 0,0,1
    0x4082_00DC, // 13c bne draw
    0x887F_0566, // 140 lbz 3,0x566(31)
    0x80A4_6000, // 144 lwz 5,0x6000(4)
    0x70A0_0004, // 148 andi. 0,5,4
    0x4182_001C, // 14c beq disc
    0x90A4_6000, // 150 stw 5,0x6000(4)                     ; refused, as the disc changed or left
    0x3800_0003, // 154 li 0,3
    0x9004_3024, // 158 stw 0,0x3024(4)
    0x3800_0007, // 15c li 0,7
    0x9004_3024, // 160 stw 0,0x3024(4)
    0x3860_00FF, // 164 li 3,0xFF
    0x987F_0508, // 168 disc: stb 3,0x508(31)
    0x3C00_A800, // 16c lis 0,0xA800
    0x6000_0040, // 170 ori 0,0,0x40
    0x9004_6008, // 174 stw 0,0x6008(4)
    0x3800_0000, // 178 li 0,0
    0x9004_600C, // 17c stw 0,0x600C(4)
    0x3800_0020, // 180 li 0,0x20
    0x9004_6010, // 184 stw 0,0x6010(4)
    0x9004_6018, // 188 stw 0,0x6018(4)
    0x3C60_0002, // 18c lis 3,2
    0x3863_0560, // 190 addi 3,3,0x560
    0x9064_6014, // 194 stw 3,0x6014(4)
    0x3800_0003, // 198 li 0,3
    0x9004_601C, // 19c stw 0,0x601C(4)
    0x4800_0078, // 1a0 b draw
    0x2C1A_0000, // 1a4 join: cmpwi 26,0                    ; Wii: looks for the silent Remotes in turn
    0x4182_0070, // 1a8 beq draw
    0x8012_0000, // 1ac lwz 0,0(18)
    0x2C00_0008, // 1b0 cmpwi 0,8
    0x4082_0064, // 1b4 bne draw                            ; the last request waits for its answer
    0x2C11_0000, // 1b8 cmpwi 17,0
    0x4082_0048, // 1bc bne talk
    0x3A10_0018, // 1c0 addi 16,16,24
    0x2C10_0060, // 1c4 cmpwi 16,96
    0x4180_0008, // 1c8 blt look
    0x3A00_0000, // 1cc li 16,0
    0x823F_0014, // 1d0 look: lwz 17,0x14(31)
    0x1C70_0004, // 1d4 mulli 3,16,4
    0x7C63_89D6, // 1d8 mullw 3,3,17
    0x3880_0003, // 1dc li 4,3
    0x7C63_2396, // 1e0 divwu 3,3,4                         ; 32 bytes for each request of the players before
    0x3863_1200, // 1e4 addi 3,3,0x1200
    0x7DFF_1A14, // 1e8 add 15,31,3
    0x7C7F_8214, // 1ec add 3,31,16
    0x8003_0500, // 1f0 lwz 0,0x500(3)
    0x2C00_0000, // 1f4 cmpwi 0,0
    0x4182_000C, // 1f8 beq talk
    0x3A20_0000, // 1fc li 17,0
    0x4800_0018, // 200 b draw
    0x7DF2_7B78, // 204 talk: mr 18,15
    0x7E43_9378, // 208 mr 3,18
    0x4800_0249, // 20c bl again
    0x39EF_0020, // 210 addi 15,15,0x20
    0x3A31_FFFF, // 214 addi 17,17,-1
    0x3C00_0080, // 218 draw: lis 0,0x80                    ; nothing, then quads of 116 corners
    0x6000_0074, // 21c ori 0,0,116
    0x901D_0000, // 220 stw 0,0(29)
    0x3BDF_1000, // 224 addi 30,31,0x1000
    0x7F23_CB78, // 228 mr 3,25
    0x4800_006D, // 22c bl quad
    0x3B1F_0500, // 230 addi 24,31,0x500
    0x3AE0_0004, // 234 li 23,4
    0x3AC0_0007, // 238 player: li 22,7
    0x8078_0000, // 23c colour: lwz 3,0(24)
    0x6063_00FF, // 240 ori 3,3,0xFF
    0x4800_0055, // 244 bl quad
    0x3B18_0003, // 248 addi 24,24,3
    0x36D6_FFFF, // 24c addic. 22,22,-1
    0x4082_FFEC, // 250 bne colour
    0x3B18_0003, // 254 addi 24,24,3
    0x36F7_FFFF, // 258 addic. 23,23,-1
    0x4082_FFDC, // 25c bne player
    0x3BDF_0C00, // 260 addi 30,31,0xC00
    0x4800_0055, // 264 bl send
    0x4800_0069, // 268 bl field
    0x801F_0004, // 26c lwz 0,4(31)
    0x7F39_0214, // 270 add 25,25,0
    0x4BFF_FE84, // 274 b frame
    0x3F20_FF00, // 278 known: lis 25,0xFF00                ; whether r3 is the signature: red if not, blue if so
    0x6339_00FF, // 27c ori 25,25,0xFF
    0x801F_0008, // 280 lwz 0,8(31)
    0x7C03_0000, // 284 cmpw 3,0
    0x4C82_0020, // 288 bnelr
    0x3F20_0000, // 28c lis 25,0
    0x6339_FFFF, // 290 ori 25,25,0xFFFF
    0x4E80_0020, // 294 blr
    0x3800_0004, // 298 quad: li 0,4                        ; four corners in the colour r3
    0x7C09_03A6, // 29c mtctr 0
    0x801E_0000, // 2a0 corner: lwz 0,0(30)
    0x901D_0000, // 2a4 stw 0,0(29)
    0x907D_0000, // 2a8 stw 3,0(29)
    0x3BDE_0004, // 2ac addi 30,30,4
    0x4200_FFF0, // 2b0 bdnz corner
    0x4E80_0020, // 2b4 blr
    0x801E_0000, // 2b8 send: lwz 0,0(30)                   ; words to the graphics processor
    0x7C09_03A6, // 2bc mtctr 0
    0x841E_0004, // 2c0 more: lwzu 0,4(30)
    0x901D_0000, // 2c4 stw 0,0(29)
    0x4200_FFF8, // 2c8 bdnz more
    0x4E80_0020, // 2cc blr
    0x7EA8_02A6, // 2d0 field: mflr 21                      ; waits for the next picture
    0x4800_0109, // 2d4 line: bl pump
    0x3C60_CC00, // 2d8 lis 3,0xCC00
    0xA063_202C, // 2dc lhz 3,0x202C(3)
    0x7C03_E000, // 2e0 cmpw 3,28
    0x7C7C_1B78, // 2e4 mr 28,3
    0x4080_FFEC, // 2e8 bge line
    0x7EA8_03A6, // 2ec mtlr 21
    0x4E80_0020, // 2f0 blr
    0x3CC0_CC00, // 2f4 card: lis 6,0xCC00                  ; selects the memory card and gives it r4 bytes from r3
    0x3800_00C0, // 2f8 li 0,0xC0
    0x9006_6800, // 2fc stw 0,0x6800(6)
    0x7C89_03A6, // 300 mtctr 4
    0x3880_0005, // 304 li 4,5
    0x8803_0000, // 308 byte: lbz 0,0(3)
    0x5400_C00E, // 30c slwi 0,0,24
    0x9006_6810, // 310 stw 0,0x6810(6)
    0x9086_680C, // 314 stw 4,0x680C(6)
    0x8006_680C, // 318 busy: lwz 0,0x680C(6)
    0x7000_0001, // 31c andi. 0,0,1
    0x4082_FFF8, // 320 bne busy
    0x3863_0001, // 324 addi 3,3,1
    0x4200_FFE0, // 328 bdnz byte
    0x4E80_0020, // 32c blr
    0x7E68_02A6, // 330 requests: mflr 19                   ; sends requests to the system, one after the other
    0x801E_0000, // 334 next: lwz 0,0(30)
    0x2C00_0000, // 338 cmpwi 0,0
    0x4182_0044, // 33c beq sent
    0x2C00_0001, // 340 cmpwi 0,1
    0x4182_0008, // 344 beq opening
    0x937E_0008, // 348 stw 27,8(30)                        ; to the file that was last opened
    0x7FC3_F378, // 34c opening: mr 3,30
    0x4800_0039, // 350 bl submit
    0x4800_006D, // 354 reply: bl answers
    0x801E_0000, // 358 lwz 0,0(30)
    0x2C00_0008, // 35c cmpwi 0,8
    0x4082_FFF4, // 360 bne reply
    0x801E_0008, // 364 lwz 0,8(30)
    0x2C00_0001, // 368 cmpwi 0,1
    0x4082_0008, // 36c bne answered
    0x837E_0004, // 370 lwz 27,4(30)
    0x3BDE_0020, // 374 answered: addi 30,30,0x20
    0x4BFF_FF59, // 378 bl field
    0x4BFF_FFB8, // 37c b next
    0x7E68_03A6, // 380 sent: mtlr 19
    0x4E80_0020, // 384 blr
    0x3C80_CD00, // 388 submit: lis 4,0xCD00                ; hands the request r3 over
    0x5463_00BE, // 38c clrlwi 3,3,2
    0x9064_0000, // 390 stw 3,0(4)
    0x3800_0001, // 394 li 0,1
    0x9004_0004, // 398 stw 0,4(4)
    0x80A4_0004, // 39c taken: lwz 5,4(4)
    0x70A0_0004, // 3a0 andi. 0,5,4
    0x4182_000C, // 3a4 beq notyet
    0x3800_000C, // 3a8 li 0,12
    0x9004_0004, // 3ac stw 0,4(4)
    0x70A0_0002, // 3b0 notyet: andi. 0,5,2
    0x4182_FFE8, // 3b4 beq taken
    0x9004_0004, // 3b8 stw 0,4(4)
    0x4E80_0020, // 3bc blr
    0x3C80_CD00, // 3c0 answers: lis 4,0xCD00               ; lets the next answer come
    0x8004_0004, // 3c4 lwz 0,4(4)
    0x7000_0004, // 3c8 andi. 0,0,4
    0x4D82_0020, // 3cc beqlr
    0x3800_000C, // 3d0 li 0,12
    0x9004_0004, // 3d4 stw 0,4(4)
    0x4E80_0020, // 3d8 blr
    0x2C1A_0000, // 3dc pump: cmpwi 26,0                    ; reads what the Wii Remotes say
    0x4D82_0020, // 3e0 beqlr
    0x7E88_02A6, // 3e4 mflr 20
    0x4BFF_FFD9, // 3e8 bl answers
    0x387F_0480, // 3ec addi 3,31,0x480
    0x8003_0000, // 3f0 lwz 0,0(3)
    0x2C00_0008, // 3f4 cmpwi 0,8
    0x4082_0008, // 3f8 bne reports
    0x4800_0059, // 3fc bl again
    0x387F_04A0, // 400 reports: addi 3,31,0x4A0
    0x8003_0000, // 404 lwz 0,0(3)
    0x2C00_0008, // 408 cmpwi 0,8
    0x4082_0040, // 40c bne pumped
    0x3CA0_C003, // 410 lis 5,0xC003
    0xA005_0008, // 414 lhz 0,8(5)
    0x2800_A137, // 418 cmplwi 0,0xA137                     ; buttons, motion, pointer and extension
    0x4082_002C, // 41c bne renew
    0x88C5_0000, // 420 lbz 6,0(5)
    0x1CC6_0018, // 424 mulli 6,6,24
    0x7CC6_FA14, // 428 add 6,6,31
    0x3800_0006, // 42c li 0,6
    0x7C09_03A6, // 430 mtctr 0
    0x8005_000A, // 434 copy: lwz 0,10(5)
    0x9006_0500, // 438 stw 0,0x500(6)
    0x38A5_0004, // 43c addi 5,5,4
    0x38C6_0004, // 440 addi 6,6,4
    0x4200_FFF0, // 444 bdnz copy
    0x4800_000D, // 448 renew: bl again
    0x7E88_03A6, // 44c pumped: mtlr 20
    0x4E80_0020, // 450 blr
    0x3800_0007, // 454 again: li 0,7
    0x9003_0000, // 458 stw 0,0(3)
    0x9343_0008, // 45c stw 26,8(3)
    0x4BFF_FF28, // 460 b submit
    0x7EC8_02A6, // 464 speak: mflr 22                  ; adds the language to the colour of the top, if asked
    0x801F_0018, // 468 lwz 0,0x18(31)
    0x2C00_0000, // 46c cmpwi 0,0
    0x4182_00A8, // 470 beq tail
    0x801F_0000, // 474 lwz 0,0(31)
    0x2C00_0000, // 478 cmpwi 0,0
    0x4082_0058, // 47c bne sysconf
    0x3CC0_CC00, // 480 lis 6,0xCC00                    ; GameCube: from the memory that keeps its settings
    0x3800_0140, // 484 li 0,0x140
    0x9006_6800, // 488 stw 0,0x6800(6)
    0x3C00_2000, // 48c lis 0,0x2000
    0x6000_0500, // 490 ori 0,0,0x0500
    0x9006_6810, // 494 stw 0,0x6810(6)
    0x3800_0035, // 498 li 0,0x35
    0x9006_680C, // 49c stw 0,0x680C(6)
    0x8006_680C, // 4a0 asked: lwz 0,0x680C(6)
    0x7000_0001, // 4a4 andi. 0,0,1
    0x4082_FFF8, // 4a8 bne asked
    0x3800_0031, // 4ac li 0,0x31
    0x9006_680C, // 4b0 stw 0,0x680C(6)
    0x8006_680C, // 4b4 told: lwz 0,0x680C(6)
    0x7000_0001, // 4b8 andi. 0,0,1
    0x4082_FFF8, // 4bc bne told
    0x8066_6810, // 4c0 lwz 3,0x6810(6)
    0x3800_0000, // 4c4 li 0,0
    0x9006_6800, // 4c8 stw 0,0x6800(6)
    0x5463_421E, // 4cc rlwinm 3,3,8,8,15
    0x4800_0044, // 4d0 b colour
    0x7FD8_F378, // 4d4 sysconf: mr 24,30               ; Wii: from the file of its settings
    0x3BDF_3E00, // 4d8 addi 30,31,0x3E00
    0x4BFF_FE55, // 4dc bl requests
    0x7F1E_C378, // 4e0 mr 30,24
    0x3C80_C003, // 4e4 lis 4,0xC003
    0x3884_0FFF, // 4e8 addi 4,4,0x0FFF
    0x3CE0_2E4C, // 4ec lis 7,0x2E4C
    0x60E7_4E47, // 4f0 ori 7,7,0x4E47
    0x38A0_0000, // 4f4 li 5,0
    0x8C04_0001, // 4f8 find: lbzu 0,1(4)               ; the value follows the name IPL.LNG
    0x54A5_402E, // 4fc slwi 5,5,8
    0x7CA5_0378, // 500 or 5,5,0
    0x7C05_3800, // 504 cmpw 5,7
    0x4082_FFF0, // 508 bne find
    0x8864_0001, // 50c lbz 3,1(4)
    0x5463_801E, // 510 slwi 3,3,16
    0x7F39_1A14, // 514 colour: add 25,25,3             ; in its green
    0x7EC8_03A6, // 518 tail: mtlr 22
    0x4BFF_FD9C, // 51c b send
];

/// What a disc loads its program with: the console calls it for what to read and where to put
/// it. Those three words follow it.
#[rustfmt::skip]
pub const LOADER: [u32; 22] = [
    0x3CC0_8120, // 000 entry: lis 6,0x8120                 ; gives its three functions
    0x3806_001C, // 004 addi 0,6,init-entry
    0x9003_0000, // 008 stw 0,0(3)
    0x3806_0020, // 00c addi 0,6,main-entry
    0x9004_0000, // 010 stw 0,0(4)
    0x3806_004C, // 014 addi 0,6,close-entry
    0x9005_0000, // 018 stw 0,0(5)
    0x4E80_0020, // 01c init: blr
    0x3CC0_8120, // 020 main: lis 6,0x8120                  ; asks once for the program and its data
    0x8006_0060, // 024 lwz 0,offset-entry(6)
    0x9005_0000, // 028 stw 0,0(5)
    0x8006_005C, // 02c lwz 0,length-entry(6)
    0x9004_0000, // 030 stw 0,0(4)
    0x8006_0058, // 034 lwz 0,where-entry(6)
    0x9003_0000, // 038 stw 0,0(3)
    0x8066_0054, // 03c lwz 3,again-entry(6)
    0x3800_0000, // 040 li 0,0
    0x9006_0054, // 044 stw 0,again-entry(6)
    0x4E80_0020, // 048 blr
    0x3C60_8001, // 04c close: lis 3,0x8001                 ; where the program starts
    0x4E80_0020, // 050 blr
    0x0000_0001, // 054 again: .long 1
];
