"""Standalone hypothetical 4G state machine. No runtime imports or media."""
from dataclasses import dataclass, field

# Ordered generation vectors. The last group is serialized locally.
GROUPS = (
    "instance image vm uid gid borrower",
    "account session issuer",
    "desktop running unlocked",
    "foreground focus_epoch display tty",
    "fixture system_flag publication sm attachment connection lease health mode provider",
    "mount anchor parent parent_generation leaf absent alias effect",
)
FIELDS = " ".join(GROUPS).split()
LIMIT = (1 << 64) - 1
INVENTORY = {"sync", "withdrawn", "absent", "lease", "references", "parent", "grant"}


@dataclass
class Entry:
    generation: int
    scope: dict
    deadline: int
    last: int = 0
    phase: str = "pending"
    section: bool = False
    closed: bool = False
    proof: bool = False
    consumed: int = 0
    allocations: int = 0
    requests: dict = field(default_factory=dict)
    outcome: str = ""
    released: set = field(default_factory=set)
    holders: int = 0

    def key(self):
        return (self.generation, tuple(self.scope.items()), "uac1", "presenter1", "vfs1")

    def close(self, proof=False):
        # Only explicit authoritative evidence can establish proof.
        self.closed = True
        self.proof |= proof
        if not self.consumed:
            self.phase = "cancelled"

    def message(self, key, kind, now, peer="trusted"):
        if peer != "trusted" or key != self.key():
            return False
        if now is None or now < self.last or now >= self.deadline:
            self.close()
        elif now is not None:
            self.last = now
        if kind == "status":
            return self.fenced(), self.drained()
        if self.closed:
            return False
        if kind in ("cancel", "revoke"):
            self.close(proof=True)
            return True
        if kind == "decision" and self.phase == "pending":
            if now > LIMIT - 300000:
                self.close()
                return False
            self.phase = "granted"
            self.deadline = now + 300000
            return True
        return False

    def enter(self, live):
        if self.closed or self.section or self.phase != "granted":
            return False
        self.section = True
        self.guards = []
        for group in GROUPS[:-1]:
            if any(live[k] != self.scope[k] for k in group.split()):
                self.close()
                return False
            self.guards.append(group)
        return True

    def commit(self, live, now=2, fresh=True):
        if not self.section or self.closed or self.phase != "granted" or not fresh:
            return False
        # Atomic local comparison of held epochs and serialized name, then handoff.
        if now is None or now < self.last or now >= self.deadline or live != self.scope:
            self.close()
            return False
        self.phase = "spent"
        self.consumed += 1
        self.allocations += 1
        self.requests = {(self.key(), r): None for r in (41, 42)}
        self.holders = 2
        return True

    def receipt(self, key, item):
        if key in self.requests and item in ("release", "reap"):
            if not self.requests[key]:
                self.requests[key] = item
                return True
        if key == self.key() and self.consumed:
            if item in ("success", "confirmed failure") and not self.outcome:
                self.outcome = item
                return True
            if item in INVENTORY and not self.holders and item not in self.released:
                self.released.add(item)
                return True
        return False

    def fenced(self):
        return self.closed and self.proof and not self.section

    def drained(self):
        return bool(self.fenced() and
                    (not self.consumed or (self.outcome and all(self.requests.values())
                     and not self.holders and self.released == INVENTORY)))


class Table:
    def __init__(self):
        self.rows = []
        self.serial = 0
        self.time = 0

    def reserve(self, instance=1, now=0):
        if now is None or now < self.time or now > LIMIT - 60000 or self.serial >= LIMIT:
            return None
        self.time = now
        for row in self.rows:
            if now >= row.deadline and not row.closed:
                row.close()
        self.rows = [r for r in self.rows if not r.drained()]
        if len(self.rows) >= 64 or any(r.scope["instance"] == instance and
                                      r.phase in ("pending", "granted") for r in self.rows):
            return None
        self.serial += 1
        scope = dict.fromkeys(FIELDS, 1)  # 1 denotes the expected value of each predicate
        scope.update(instance=instance, leaf="New", effect="mkdir")
        row = Entry(self.serial, scope, now + 60000, now)
        self.rows.append(row)
        return row


def granted(table=None):
    row = (table or Table()).reserve()
    assert row.message(row.key(), "decision", 1)
    return row


def refused(row):
    assert not (row.consumed or row.allocations or row.requests)


def lifecycle():
    for delta in (-1, 0, 1):
        p = Table().reserve()
        assert p.message(p.key(), "decision", 60000 + delta) == (delta < 0)
        g = granted()
        assert g.enter(g.scope)
        assert g.commit(g.scope, 300001 + delta) == (delta < 0)
        print("PASS deadlines", delta)
    for reason in ("Escape", "presenter loss", "focus interruption", "restart", "cancel"):
        r = Table().reserve()
        if reason == "cancel":
            assert r.message(r.key(), "cancel", 1)
        else:
            r.close(proof=True)
        assert not r.message(r.key(), "decision", 2)
        assert not r.message(r.key(), "cancel", 3)
        assert r.message(r.key(), "status", 4) == (True, True)
        refused(r)
        print("PASS pending", reason)
    t = Table()
    r = t.reserve()
    assert not t.reserve() and not r.enter(r.scope)
    for kind in ("decision", "cancel", "status", "revoke"):
        assert not r.message(r.key(), kind, 0, "unknown")
    for i in range(len(r.key())):
        bad = list(r.key())
        bad[i] = None
        assert not r.message(tuple(bad), "decision", 0)
    assert r.message(r.key(), "decision", 1) and not t.reserve(now=1)
    assert not r.message(r.key(), "decision", 50) and r.deadline == 300001
    assert r.enter(r.scope) and not r.commit(r.scope, 51, fresh=False)
    assert r.message(r.key(), "revoke", 52)
    assert not r.message(r.key(), "revoke", 53)
    assert r.message(r.key(), "status", 54) == (False, False)
    r.section = False
    assert r.message(r.key(), "status", 55) == (True, True)
    new = t.reserve(now=56)
    assert not new.message(r.key(), "decision", 57)
    assert not t.reserve(2, 55) and not t.reserve(2, None)
    assert not t.reserve(2, LIMIT - 59999)
    t.serial = LIMIT
    assert not t.reserve(2, 58)
    assert not new.message(new.key(), "decision", None)
    late = Table().reserve(now=LIMIT - 60000)
    assert not late.message(late.key(), "decision", LIMIT - 59999)
    g = granted()
    assert g.enter(g.scope) and not g.commit(g.scope, None)
    refused(g)
    g = granted()
    assert g.enter(g.scope) and not g.commit(g.scope, 0)
    refused(g)
    print("PASS correlation lost decision/status replay clock ID overflow")


def ordering():
    for name in FIELDS:
        r = granted()
        changed = dict(r.scope, **{name: 0})
        if r.enter(changed):
            assert not r.commit(changed)
        refused(r)
        print("PASS mismatch", name)
    # Dropped notices change authoritative epochs without calling close.
    events = dict(revoke=None, lock="unlocked", logout="session", switch="desktop",
                  disconnect="connection", downgrade="mode", death="provider",
                  replacement="attachment", focus="focus_epoch", restart="issuer",
                  expiry=None, exec="image", credentials="uid", exit="instance",
                  suspension="running", withdrawal="publication", rename="parent_generation",
                  collision="alias", nested="mount", routing="tty")
    for event, epoch in events.items():
        for first in ("closure", "accept"):
            r = granted()
            live = r.scope.copy()
            assert r.enter(live) and r.guards == list(GROUPS[:-1])
            if first == "accept":
                assert r.commit(live)
            now = 300001 if event == "expiry" else 3
            if epoch:
                live[epoch] += 1
            if event == "revoke":
                assert r.message(r.key(), "revoke", now)
            if first == "closure":
                assert not r.commit(live, now)
                refused(r)
            else:
                if live != r.scope or now >= r.deadline:
                    r.close()
                assert (r.consumed, r.allocations, len(r.requests)) == (1, 1, 2)
            assert r.closed and r.message(r.key(), "status", now) == (False, False)
            r.section = False
            if event != "revoke":
                assert r.message(r.key(), "status", now) == (False, False)
                r.close(proof=True)  # Separate authoritative closure receipt.
            assert r.message(r.key(), "status", now) == (True, first == "closure")
            assert not r.enter(r.scope) and not r.commit(r.scope, now)
            print("PASS order", event, first, r.consumed, len(r.requests))


def settlement():
    t = Table()
    for result in ("success", "confirmed failure", "unknown"):
        r = granted(t)
        assert r.enter(r.scope) and r.commit(r.scope)
        assert not r.commit(r.scope)
        r.section = False
        r.close(False)
        assert r.message(r.key(), "status", 3) == (False, False)
        r.close(proof=True)
        r.holders -= 1
        assert not r.receipt(r.key(), "withdrawn")
        r.holders -= 1
        for item in ("timeout", "cancel", "DMA", "replacement", "clean hash", "provider loss"):
            assert not r.receipt(r.key(), item)
        for key in r.requests:
            assert not r.receipt((("replacement",), key[1]), "release")
        a, b = r.requests
        assert r.receipt(a, "release") and not r.receipt(a, "release")
        assert not r.receipt(("replacement",), "success")
        if result == "confirmed failure":
            assert r.receipt(r.key(), result)
        for item in sorted(INVENTORY):
            assert r.receipt(r.key(), item) and not r.drained()
        assert r.receipt(b, "reap")
        if result == "success":
            assert not r.drained() and r.receipt(r.key(), result)
        if result != "unknown":
            assert not r.receipt(r.key(), result)
        assert r.message(r.key(), "status", 4) == (True, result != "unknown")
        print("PASS settlement", result, r.generation, r.requests[a], r.requests[b], r.drained())
    for i in range(2, 65):
        assert t.reserve(i)
    assert len(t.rows) == 64 and not t.reserve(65)
    assert not t.reserve(65, 60000)
    expired = t.rows[1]
    assert expired.closed and not expired.fenced()
    expired.close(proof=True)
    assert t.reserve(65, 60000) and r in t.rows and not r.drained()
    print("PASS capacity 64 including unresolved, 65 refused, expiry retains unknown")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Assertions required")
    lifecycle()
    ordering()
    settlement()
