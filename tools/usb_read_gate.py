"""One-client read-only NBD fixture, with a one-shot exact-range reply gate."""

import json
import os
import socket
import struct
import threading
import time


class ReadGate:
    def __init__(self, media, path, journal):
        self.media = media
        self.journal = journal
        self.path = path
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
            with client, self.media.open("rb") as disk, client.makefile("rb") as requests:
                client.sendall(struct.pack(">8sQQI124x", b"NBDMAGIC", 0x420281861253,
                                           os.fstat(disk.fileno()).st_size, 3))
                while header := requests.read(28):
                    magic, op, cookie, offset, length = struct.unpack(">IIQQI", header)
                    if magic != 0x25609513 or op not in (0, 2) or length > 4 * 1024 * 1024:
                        raise ValueError("unexpected NBD request")
                    if op == 2:
                        return
                    data = os.pread(disk.fileno(), length, offset)
                    if len(data) != length:
                        raise ValueError("short fixture read")
                    if self.arm.is_set() and (offset, length) == (512, 1024):
                        self.arm.clear()
                        self.note("hold", cookie=cookie, offset=offset, length=length)
                        self.held.set()
                        if not self.release.wait(3):
                            raise TimeoutError("independent backend watchdog")
                        self.note("release", cookie=cookie)
                    client.sendall(struct.pack(">IIQ", 0x67446698, 0, cookie) + data)
        except (OSError, ValueError, struct.error) as error:
            self.note("backend-error", detail=str(error))

    def close(self):
        self.closed.set()
        self.release.set()
        self.worker.join(2)
        self.listener.close()
        self.path.unlink(missing_ok=True)
