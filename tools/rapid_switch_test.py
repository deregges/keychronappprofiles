"""Does the mouse drop profile switches sent in quick succession?

Sends A -> B -> A with a given gap between commands (fire-and-forget, like the
app's watcher did), then reads which slot the mouse actually ended on.
Restores the original slot afterwards.

Usage: python rapid_switch_test.py [A] [B]     (0-based slots, default 3 and 0)
"""
import sys
import time
import hid

VID, USAGE_PAGE = 0x3434, 0xFFC1


def open_dev():
    path = next(d["path"] for d in hid.enumerate(VID) if d["usage_page"] == USAGE_PAGE)
    dev = hid.device()
    dev.open_path(path)
    return dev


def switch(dev, slot):
    dev.write(bytes([0xB5, 0x0E, slot, 0x03]) + bytes(17))


def active(dev):
    dev.write(bytes([0xB3, 0x06, 0x00]) + bytes(61))
    end = time.time() + 1.0
    while time.time() < end:
        r = dev.read(64, 50)
        if r and r[0] == 0xB4 and r[1] == 0x06:
            return r[2]
    return None


def main():
    a = int(sys.argv[1]) if len(sys.argv) > 1 else 3
    b = int(sys.argv[2]) if len(sys.argv) > 2 else 0
    dev = open_dev()
    original = active(dev)
    print(f"original slot: {original + 1}")
    try:
        for gap_ms in (1000, 500, 300, 150, 50, 0):
            switch(dev, b)
            time.sleep(1.0)  # settle on B first
            switch(dev, a)
            time.sleep(gap_ms / 1000)
            switch(dev, b)
            time.sleep(gap_ms / 1000)
            switch(dev, a)
            time.sleep(1.0)  # let it settle, then see where it landed
            got = active(dev)
            ok = "ok" if got == a else "DROPPED"
            print(f"gap {gap_ms:>4} ms: {a + 1} -> {b + 1} -> {a + 1}  ended on slot {got + 1 if got is not None else '?'}  {ok}")
    finally:
        switch(dev, original)
        time.sleep(0.5)
        print(f"restored slot: {active(dev) + 1}")
        dev.close()


if __name__ == "__main__":
    main()
