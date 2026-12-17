"""Fail-closed reader for the COMP-05 per-CPU qualification rings."""
import os
import struct

CAPACITY = 8192
ROW = struct.Struct("<8Q")


class Incomplete(Exception):
    pass


def is_guest(command):
    return (isinstance(command, (list, tuple)) and bool(command)
            and os.path.basename(command[0]) == "qemu-system-x86_64"
            and "-cdrom" in command and "--version" not in command)


def read_exact(reader, offset, length):
    buf = bytearray()
    while len(buf) < length:
        chunk = reader(length - len(buf), offset + len(buf))
        if not chunk:
            raise Incomplete(f"short read at {offset}: {len(buf)}/{length}")
        buf.extend(chunk)
    return buf


def drain(reader, base, seen, stream, final=False):
    head = int.from_bytes(read_exact(reader, base, 8), "little")
    if not seen <= head <= seen + CAPACITY:
        raise Incomplete(f"ring discontinuity {seen} -> {head}")
    while seen < head:
        slot = seen % CAPACITY
        count = min(head - seen, CAPACITY - slot)
        data = read_exact(reader, base + 8 + ROW.size * slot, ROW.size * count)
        for index, row in enumerate(ROW.iter_unpack(data)):
            if row[0] != seen + index + 1:
                if final or row[0] > seen + index + 1:
                    raise Incomplete(f"unpublished or overwritten record {seen+index+1}")
                return seen
        if stream.write(data) != len(data):
            raise Incomplete("short trace write")
        seen += count
    return seen


def verdict(returncode, collector, guest_failed, complete):
    if returncode < 0 or returncode in (130, 143):
        return "HOST_INTERRUPTION"
    if collector == "ERROR":
        return "COLLECTOR_FAILURE"
    if guest_failed:
        return "GUEST_FAILURE"
    if returncode or collector != "COMPLETE" or not complete:
        return "INCOMPLETE"
    return "PASS"
