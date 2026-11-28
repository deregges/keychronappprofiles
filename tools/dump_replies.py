"""Print raw replies to the read commands the Keychron Launcher sends on connect.

Protocol research helper. Sends only commands seen in the Launcher's own traffic:
  B5 02 01   device info          -> B6
  B3 06 00   active profile        -> B4
  B3 61 00   (unknown, read)       -> B4
  B3 62 07   (unknown, read)       -> B4
  B3 62 08   (unknown, read)       -> B4

Usage: python dump_replies.py
"""
import time
import hid

VID, USAGE_PAGE = 0x3434, 0xFFC1
QUERIES = [
    ("device info", 0xB5, 20, [0x02, 0x01]),
    ("profile 06", 0xB3, 63, [0x06, 0x00]),
    ("cmd 61", 0xB3, 63, [0x61, 0x00]),
    ("cmd 62 07", 0xB3, 63, [0x62, 0x07]),
    ("cmd 62 08", 0xB3, 63, [0x62, 0x08]),
]


def main():
    path = next(d["path"] for d in hid.enumerate(VID) if d["usage_page"] == USAGE_PAGE)
    dev = hid.device()
    dev.open_path(path)
    try:
        for label, report, length, payload in QUERIES:
            dev.write(bytes([report]) + bytes(payload) + bytes(length - len(payload)))
            end = time.time() + 0.6
            while time.time() < end:
                r = dev.read(64, 50)
                if r and r[0] in (0xB4, 0xB6) and r[1] == payload[0]:
                    data = r[1:]
                    while data and data[-1] == 0:
                        data = data[:-1]
                    print(f"{label:<12} {r[0]:02X}: " + " ".join(f"{b:02x}" for b in data))
                    break
            else:
                print(f"{label:<12} (no reply)")
    finally:
        dev.close()


if __name__ == "__main__":
    main()
