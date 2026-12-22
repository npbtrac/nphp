"""What a page holds (count_page.php): PHP's bytes, and the design's for the same values.

The design (dev-docs/06-memory-design.md): a string is a 24-byte header and
its bytes; an array a 32-byte header, then 16 bytes for each value it has
room for, and in a table 12 more for its key and hash, and 2 places in an
index, of 1 byte each up to 128 elements and of 4 past that; an object 32 bytes and 16 for each declared
property; a closure 48 and 16 for each variable it takes; a reference 24.
Blocks come in steps of 8 bytes to 128, then 4 sizes to each doubling."""
import collections, sys


def round_block(needed_size):
    if needed_size <= 128:
        return max(16, (needed_size + 7) // 8 * 8)
    step_size = 1 << ((needed_size - 1).bit_length() - 3)
    return (needed_size + step_size - 1) // step_size * step_size


def count_array(is_table, element_count):
    if element_count == 0:
        return 0  # one block, shared by every empty array
    if not is_table:
        return round_block(32 + 16 * element_count)
    room_count = 2
    while room_count < element_count:
        room_count *= 2
    index_size = 2 * room_count * (1 if room_count <= 128 else 4)
    return round_block(32 + 28 * room_count + index_size)


php_bytes, own_bytes, block_count = (collections.Counter() for _ in range(3))
written_bytes = collections.Counter()
detail_items = collections.Counter()
for page_line in open(sys.argv[1]):
    kind_name, *field_items = page_line.split()
    if kind_name == "memory":
        print("PHP's memory in use, its peak:", *(f"{int(x):,}" for x in field_items))
        continue
    php_size, *detail = map(int, field_items)
    is_written = False
    if kind_name == "text":
        own_size, is_written = round_block(24 + detail[0]), detail[1]
        detail_items["text bytes"] += 0 if is_written else detail[0]
    elif kind_name in ("list", "table"):
        own_size, is_written = count_array(kind_name == "table", detail[0]), detail[2]
        if not is_written:
            detail_items[kind_name + " elements"] += detail[0]
            detail_items[kind_name + " empty"] += detail[0] == 0
            detail_items[kind_name + " of whole numbers only"] += detail[0] > 0 and detail[4] == detail[0]
            detail_items[kind_name + " of floats only"] += detail[0] > 0 and detail[5] == detail[0]
            detail_items[kind_name + " up to 8"] += 0 < detail[0] <= 8
    elif kind_name == "object":
        own_size = round_block(32 + 16 * detail[0])
        detail_items["object properties"] += detail[0]
    elif kind_name == "closure":
        own_size = round_block(48 + 16 * detail[0])
    else:
        own_size = 24
    if is_written:
        written_bytes[kind_name] += php_size
        block_count["written " + kind_name] += 1
        continue
    php_bytes[kind_name] += php_size
    own_bytes[kind_name] += own_size
    block_count[kind_name] += 1
for kind_name in ("text", "list", "table", "object", "closure", "reference"):
    print(f"{kind_name:10} {block_count[kind_name]:8,} {php_bytes[kind_name]:12,} {own_bytes[kind_name]:12,}")
print(f"{'all':10} {sum(block_count[k] for k in php_bytes):8,} {sum(php_bytes.values()):12,} {sum(own_bytes.values()):12,}")
print("written in the code:", {k: (block_count['written ' + k], v) for k, v in written_bytes.items()})
print(dict(detail_items))
