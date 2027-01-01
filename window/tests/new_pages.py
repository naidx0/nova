"""Which pages a database of Nova got meanwhile, and what is another one in each: for `rests.py`. What is new lies in the log beside it."""
import pathlib, re, struct


class Pages:
    def __init__(self, folder):
        self.folder, self.had, self.was = pathlib.Path(folder), {}, {}
        self.new()

    def frames(self, log):
        """Each page in the log of a database, in its order: where it lies there, its number and what it says."""
        try: all = log.read_bytes()
        except OSError: return
        if len(all) < 32: return
        size = struct.unpack_from(">I", all, 8)[0]
        for n, at in enumerate(range(32, len(all) - size - 23, size + 24)):
            yield n, struct.unpack_from(">I", all, at)[0], all[at:at + 24], all[at + 24:at + 24 + size]

    def new(self):
        """A line for each page since the last call."""
        lines = []
        for log in sorted(self.folder.glob("*.db-wal")):
            had, was = self.had.setdefault(log.name, {}), self.was.setdefault(log.name, {})
            for n, page, head, says in self.frames(log):
                if had.get(n) == head: continue
                had[n] = head
                old = was.get(page, b"")
                was[page] = says
                differs = {i for i in range(0, len(says), 16) if says[i:i + 16] != old[i:i + 16]}
                # With a little of what stands around it, or nobody knows what it is about.
                near = sorted({i + by for i in differs for by in (-32, -16, 0, 16, 32)} & set(range(0, len(says), 16)))
                words = b" ".join(re.findall(rb"[ -~]{5,}", b"".join(says[i:i + 16] for i in near))).decode()
                lines.append(f"{log.name[:-4]} page {page}, {len(differs) * 16} bytes of it: {words[:150]}")
        return lines
