#!/usr/bin/env python3
"""Convert a BOSS Tone Studio MIDI trace log into a masked test fixture.

Usage: python3 -I tools/bts_trace_to_fixture.py <log> > fixture.trace

Input lines (all others are ignored):
  [trace] -> $$midi_send ['<hex>', ...]    host to amp
  [trace] <- midi.message ['<hex>', ...]   amp to host
Only SysEx messages are kept. Every DT1, in both directions, is written without
its data and checksum (patches and the amp's system settings are the user's own),
except DT1s to the current patch number (wire address 00 01 00 00) and to editor
mode (7F 00 00 01), which stay in full. BTS cuts each traced argument to 120 hex
characters; a cut message has no trailing F7. A cut message that is not a masked
DT1 is an error.
"""
import re
import sys

DT1_HEAD = "F0410000000033" + "12"
CUT_AT = 120


KEEP = ([0x00, 0x01, 0x00, 0x00], [0x7F, 0x00, 0x00, 0x01])


def masked_area(addr):
    """addr: 4 wire address bytes. Every DT1 is masked except the whitelist."""
    return addr not in KEEP


def convert(path):
    out = []
    for lineno, line in enumerate(open(path, encoding="utf-8", errors="replace"), 1):
        if not line.startswith("[trace] "):
            continue
        rest = line[len("[trace] "):]
        if rest.startswith("-> $$midi_send "):
            arrow = ">"
        elif rest.startswith("<- midi.message "):
            arrow = "<"
        else:
            continue
        for hexs in re.findall(r"'([0-9A-Fa-f]*)'", rest):
            hexs = hexs.upper()
            if not hexs.startswith("F0"):
                continue
            cut = not hexs.endswith("F7")
            if cut and len(hexs) != CUT_AT:
                sys.exit(f"line {lineno}: unterminated message of unexpected length")
            b = bytes.fromhex(hexs)
            if len(b) >= 12 and b[1] == 0x41 and b[6] == 0x33 and b[7] == 0x12 and masked_area(list(b[8:12])):
                addr = b[8:12].hex().upper()
                if cut:
                    n = len(b) - 12
                    out.append(f"{arrow} DT1 {addr} len>={n} masked")
                else:
                    n = len(b) - 12 - 2  # checksum and F7
                    out.append(f"{arrow} DT1 {addr} len={n} masked")
            elif cut:
                sys.exit(f"line {lineno}: cut message that is not a masked DT1")
            else:
                out.append(f"{arrow} {hexs}")
    return out


def main():
    if len(sys.argv) != 2:
        sys.exit("usage: bts_trace_to_fixture.py <log>")
    print("# BOSS Tone Studio trace, patch data masked (tools/bts_trace_to_fixture.py)")
    for l in convert(sys.argv[1]):
        print(l)


if __name__ == "__main__":
    main()
