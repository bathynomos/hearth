"""Writes the bytes of an Intel HEX file: ihex.py <input> <output>."""

import sys

memory = {}
base = 0
with open(sys.argv[1], encoding="ascii") as lines:
    for line in lines:
        if not line.startswith(":"):
            continue
        record = bytes.fromhex(line[1:].strip())
        if sum(record) & 0xFF:
            sys.exit("wrong checksum: " + line.strip())
        size, address, kind = record[0], int.from_bytes(record[1:3]), record[3]
        data = record[4 : 4 + size]
        if kind == 0:
            memory.update({base + address + i: byte for i, byte in enumerate(data)})
        elif kind == 4:
            base = int.from_bytes(data) << 16
with open(sys.argv[2], "wb") as output:
    output.write(bytes(memory.get(i, 0) for i in range(min(memory), max(memory) + 1)))
