"""What went over the wire around each session that broke off.

usage: trace.py <recording> <the driver's output> <folder of the events>"""
import os, re, struct, sys, zlib
from collections import defaultdict

recording, told, folder = sys.argv[1:4]
MOST, LINES = 10, 70
ARQ, STOP, FRAGMENT, ASQ, SYN, FIN, RESET = 2, 4, 8, 16, 32, 64, 128


def packets(path):
    with open(path, "rb") as file:
        head = file.read(24)
        nano = struct.unpack("<I", head[:4])[0] == 0xA1B23C4D
        while len(line := file.read(16)) == 16:
            seconds, part, kept, _ = struct.unpack("<IIII", line)
            frame = file.read(kept)
            if frame[12:14] != b"\x08\x00" or frame[23] != 17:
                continue
            at = 14 + 4 * (frame[14] & 15)
            source, target, length = struct.unpack(">HHH", frame[at : at + 6])
            yield seconds + part / (1e9 if nano else 1e6), source, target, frame[at + 8 : at + length]


def decode(wire):
    if len(wire) < 8 or zlib.crc32(wire[:-4]) != struct.unpack(">I", wire[-4:])[0]:
        return f"{len(wire)} bytes, no packet of the old kind"
    a, b, end, at = wire[0], wire[1], len(wire) - 4, 4
    words = [f"seq {struct.unpack('>H', wire[2:4])[0]}"]

    def word():
        nonlocal at
        at += 2
        return struct.unpack(">H", wire[at - 2 : at])[0]

    if b & 4:
        words.append(f"ack {word()}")
    if b & 8:
        words.append(f"also up to {word()}")
    if b >> 4:
        words.append(f"bits {wire[at:at + (b >> 4)].hex()}")
        at += b >> 4
    if b & 3:
        words.append(f"low bits {b & 3}")
    if a & ARQ:
        words.append(f"id {word()}")
    current = 0
    if a & FRAGMENT:
        group, current, total = word(), word(), word()
        words.append(f"part {current + 1} of {total} (group {group})")
    if a & ASQ:
        at += 2 if a & ARQ else 1
    words += [name for bit, name in [(SYN, "SYN"), (STOP, "STOP"), (FIN, "FIN"), (RESET, "RESET"), (1, "bit 0")] if a & bit]
    if end > at and not (a & STOP and a & FIN) and current == 0:
        words.append(f"op {word():#06x} body {end - at}")
    elif end > at:
        words.append(f"{end - at} more bytes")
    return " ".join(words)


text = open(told, errors="replace").read()
zero = float(re.search(r"clock zero at unix ([0-9.]+)", text)[1])
names = sorted(set(re.findall(r"\bLab[a-z]+\b", text)) - {"Labhelpa"})
broken = [
    (float(at), who, why)
    for at, who, why in re.findall(r"\[\s*([0-9.]+) (\w+)\] SESSION ENDED: Err\((.*)\)", text)
    if "InvalidCredentials" not in why
]
for at, who, words in re.findall(r"\[\s*([0-9.]+) (\w+)\] !! no (?:zone change|camp): (nothing came.*)", text):
    broken.append((float(at), who, words))
broken.sort()

# Every flow, from its first datagram on; the client speaks first.
flows, open_flows, number = {}, {}, 0
for when, source, target, wire in packets(recording):
    number += 1
    key = (min(source, target), max(source, target))
    flow = open_flows.get(key)
    # A client that speaks again on a port whose connection has closed.
    again = (
        flow is not None
        and source == flow["client"]
        and flow["closed"]
        and when - flow["end"] > 0.5
        and len(wire) > 8
        and wire[0] & SYN
    )
    if flow is None or when - flow["end"] > 60 or again:
        before = flow["end"] if again else None
        flow = {"client": source, "server": target, "start": when, "seen": [], "names": set(), "id": None, "closed": False, "before": before}
        open_flows[key] = flow
        flows[number] = flow
    flow["end"] = when
    mine = source == flow["client"]
    if not mine and len(wire) > 8 and wire[0] & STOP:
        flow["closed"] = True
    if mine and len(flow["seen"]) < 60:
        flow["names"].update(name for name in names if name.encode() in wire)
        if account := re.search(rb"#(\d+)\x00", wire):
            flow["id"] = account[1].decode()
    flow["seen"].append((when, mine, wire))
owners = defaultdict(set)
for flow in flows.values():
    if flow["id"] and len(flow["names"]) == 1:
        owners[flow["id"]] |= flow["names"]
for flow in flows.values():
    if not flow["names"]:
        flow["names"] = set(owners.get(flow["id"], ()))
print(f"{number} datagrams in {len(flows)} flows; {len(broken)} sessions broke off")
# The server may still know the port of a connection that has closed.
for flow in flows.values():
    if flow["before"]:
        asked = [when for when, mine, _ in flow["seen"] if mine]
        heard = [when for when, mine, _ in flow["seen"] if not mine]
        print(
            f"PORT AGAIN at {flow['start'] - zero:.3f}: {'/'.join(flow['names']) or '?'} speaks to {flow['server']} from port {flow['client']}, "
            f"silent for {flow['start'] - flow['before']:.1f} s; "
            + (f"first answer after {heard[0] - flow['start']:.1f} s, {sum(when < heard[0] for when in asked)} packets sent until then" if heard else f"no answer to {len(asked)} packets in {flow['end'] - flow['start']:.1f} s")
        )

for at, who, why in broken[:MOST]:
    moment = zero + at
    print(f"\n##### {who} at {at:.3f}: {why}")
    path = os.path.join(folder, f"events-{who}.txt")
    if os.path.exists(path):
        lines = []
        for line in open(path, errors="replace"):
            if (m := re.match(r"\[\s*([0-9.]+)\]", line)) and at - 32 <= float(m[1]) <= at + 0.2:
                if not re.search(r"World\((Position|HitPoints|Spawns|MotionAnswer|Doors|Inventory)", line):
                    lines.append(line.rstrip()[:230])
        print("\n".join("   told " + line for line in lines[-24:]))
    of_them = [flow for flow in flows.values() if who in flow["names"] and flow["start"] < moment and flow["end"] > moment - 34]
    for flow in sorted(of_them, key=lambda flow: flow["start"])[-5:]:
        shown = [packet for packet in flow["seen"] if moment - 34 <= packet[0] <= moment + 2]
        print(f"  -- port {flow['client']} to {flow['server']}, from {flow['start'] - zero:.3f} to {flow['end'] - zero:.3f}, {len(flow['seen'])} datagrams")
        # A request that nobody answered, a minute and a half ago.
        if "nothing came" in why:
            print("     (around the request)")
            for when, mine, wire in flow["seen"]:
                if moment - 91.5 <= when <= moment - 80:
                    print(f"     {when - zero:9.3f} {'client' if mine else 'SERVER'} {decode(wire)}")
            print("     (and at the end)")
        # The way in is long and dull: its beginning and its end.
        if len(shown) > LINES:
            print(f"     ({len(shown) - LINES} left out)")
            shown = shown[-LINES:]
        for when, mine, wire in shown:
            print(f"     {when - zero:9.3f} {'client' if mine else 'SERVER'} {decode(wire)}")
