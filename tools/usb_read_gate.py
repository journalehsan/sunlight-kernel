"""One-client read-only NBD fixture, with a one-shot exact-range reply gate."""

import json
import os
import socket
import struct
import threading
import time


class ReadGate:
    def __init__(self, media, path, journal, write_payload=None, hold_flush=False, succeed=False,
                 read_range=(512, 1024), modify_then_fail=False, fat_fault=None):
        self.fat_fault = fat_fault
        self.hid_holds = {op: (threading.Event(), threading.Event()) for op in (1, 3)}
        self.modify_then_fail = modify_then_fail
        self.read_range = read_range
        self.media = media
        self.journal = journal
        self.path = path
        self.write_payload = write_payload
        self.hold_flush = hold_flush
        self.succeed = succeed
        self.arm = threading.Event()
        self.held = threading.Event()
        self.release = threading.Event()
        self.listener = socket.socket(socket.AF_UNIX)
        self.listener.bind(str(path))
        self.listener.listen(1)
        self.listener.settimeout(1)
        self.closed = threading.Event()
        self.lock = threading.Lock()
        self.sequence = 0
        self.worker = threading.Thread(target=self.serve, daemon=True)
        self.worker.start()

    def note(self, event, **fields):
        with self.lock, self.journal.open("a") as out:
            self.sequence += 1
            print(json.dumps(dict(seq=self.sequence, ns=time.monotonic_ns(),
                                  event=event, **fields)), file=out)

    def serve(self):
        try:
            while not self.closed.is_set():
                try:
                    client, _ = self.listener.accept()
                    break
                except TimeoutError:
                    continue
            else:
                return
            with client, self.media.open("r+b" if self.fat_fault or (self.succeed or self.modify_then_fail) and self.write_payload else "rb") as disk, client.makefile("rb") as requests:
                client.sendall(struct.pack(">8sQQI124x", b"NBDMAGIC", 0x420281861253,
                                           os.fstat(disk.fileno()).st_size,
                                           5 if self.hold_flush or self.fat_fault else 3 if self.write_payload is None else 1))
                while header := requests.read(28):
                    magic, op, cookie, offset, length = struct.unpack(">IIQQI", header)
                    if magic != 0x25609513 or op not in (0, 1, 2, 3) or length > 4 * 1024 * 1024:
                        raise ValueError("unexpected NBD request")
                    if op == 2:
                        return
                    if self.fat_fault and op in (1, 3):
                        status = self.fat_request(disk, requests, op, offset, length, cookie)
                        client.sendall(struct.pack(">IIQ", 0x67446698, status, cookie))
                        continue
                    if op == 3:
                        if self.succeed and self.hold_flush and self.held.is_set() and not offset and not length:
                            os.fsync(disk.fileno())
                            self.note("flush-teardown-reply", cookie=cookie)
                            client.sendall(struct.pack(">IIQ", 0x67446698, 0, cookie))
                            continue
                        if not self.hold_flush or not self.arm.is_set() or offset or length:
                            raise ValueError("unexpected fixture flush")
                        self.arm.clear()
                        self.note("flush-hold", cookie=cookie)
                        self.held.set()
                        if not self.release.wait(10):
                            raise TimeoutError("independent flush backend watchdog")
                        if self.succeed:
                            os.fsync(disk.fileno())
                        self.note("flush-success-reply" if self.succeed else "flush-failure-reply", cookie=cookie)
                        client.sendall(struct.pack(">IIQ", 0x67446698, 0 if self.succeed else 5, cookie))
                        continue
                    if op == 1:
                        if (self.write_payload is None or not self.arm.is_set()
                                or (offset, length) != (1024, len(self.write_payload))
                                or requests.read(length) != self.write_payload):
                            raise ValueError("unauthorized fixture write")
                        self.arm.clear()
                        self.note("write-hold", cookie=cookie, offset=offset, length=length)
                        self.held.set()
                        if not self.release.wait(10):
                            raise TimeoutError("independent write backend watchdog")
                        if (self.succeed or self.modify_then_fail) and os.pwrite(disk.fileno(), self.write_payload, offset) != length:
                            raise OSError("short fixture write")
                        if self.modify_then_fail:
                            self.note("modified-before-eio", cookie=cookie, offset=offset, length=length)
                        self.note("write-success-reply" if self.succeed else "write-failure-reply", cookie=cookie)
                        client.sendall(struct.pack(">IIQ", 0x67446698, 0 if self.succeed else 5, cookie))
                        continue
                    data = os.pread(disk.fileno(), length, offset)
                    if len(data) != length:
                        raise ValueError("short fixture read")
                    if not self.fat_fault and self.arm.is_set() and (offset, length) == self.read_range:
                        self.arm.clear()
                        self.note("hold", cookie=cookie, offset=offset, length=length)
                        self.held.set()
                        if not self.release.wait(3):
                            raise TimeoutError("independent backend watchdog")
                        self.note("release", cookie=cookie)
                    client.sendall(struct.pack(">IIQ", 0x67446698, 0, cookie) + data)
        except (OSError, ValueError, struct.error) as error:
            self.note("backend-error", detail=str(error))

    def fat_request(self, disk, requests, op, offset, length, cookie):
        import hashlib

        payload = requests.read(length) if op == 1 else b""
        if not self.arm.is_set() or self.held.is_set():
            self.note("unexpected-mutation", op=op, offset=offset, length=length)
            return 5
        if self.fat_fault[2] == "hid":
            held, release = self.hid_holds[op]
            if not held.is_set():
                self.note("hid-hold", op=op, offset=offset, length=length)
                held.set()
                if not release.wait(10):
                    raise TimeoutError("HID backend watchdog")
        if op == 3:
            os.fsync(disk.fileno())
            self.note("flush-success-reply", cookie=cookie)
            return 0
        if len(payload) != length or length != 512 or offset % 512:
            raise ValueError("unexpected FAT write extent")
        target, name, mode = self.fat_fault
        before = os.pread(disk.fileno(), length, offset)
        # Skip initial file creation. Select its directory update once the
        # entry contains both the allocated cluster and the written size.
        fault = mode != "hid" and offset == target * 512 and any(
            entry[:11] == name and int.from_bytes(entry[28:32], "little") == 41
            and (entry[20:22] != b"\0\0" or entry[26:28] != b"\0\0")
            for entry in (payload[i:i + 32] for i in range(0, 512, 32))
        )
        fields = dict(cookie=cookie, lba=offset // 512, length=length,
                      before=hashlib.sha256(before).hexdigest(),
                      payload=hashlib.sha256(payload).hexdigest())
        if fault:
            self.note("write-hold", **fields)
            self.held.set()
            if not self.release.wait(15):
                raise TimeoutError("independent FAT write watchdog")
        if not fault or mode == "media-error":
            if os.pwrite(disk.fileno(), payload, offset) != length:
                raise OSError("short fixture write")
            if fault:
                os.fsync(disk.fileno())
                self.note("modified-before-eio", **fields)
        self.note("write-failure-reply" if fault else "write-success-reply", **fields)
        return 5 if fault else 0

    def close(self):
        self.closed.set()
        self.release.set()
        for _, release in self.hid_holds.values():
            release.set()
        self.worker.join(2)
        self.listener.close()
        self.path.unlink(missing_ok=True)
