"""Write the deterministic FAT payload for large-private-map.c to stdout."""
import sys

PAGE = 4096
SIZE = int(sys.argv[1]) if len(sys.argv) == 2 else 43_945_840
cycle = b"".join(
    bytes((page + index * 7 + 1) % 251 for index in range(PAGE))
    for page in range(251)
)
for _ in range(SIZE // len(cycle)):
    sys.stdout.buffer.write(cycle)
sys.stdout.buffer.write(cycle[: SIZE % len(cycle)])
