"""Read / switch the active onboard profile of a Keychron mouse (via the 3434:D028 receiver).

Protocol (captured from launcher.keychron.com), two channels on usage page 0xFFC1:
  short : output report 0xB5 (20 bytes)  -> replies on input report 0xB6
  long  : output report 0xB3 (63 bytes)  -> replies on input report 0xB4
  switch : B5  0e <slot> 03
  query  : B3  06 00   -> B4  06 <slot> 00 00 00 <dpi LE16> ...

Usage:  python keychron_profile.py            # show active slot
        python keychron_profile.py <slot>     # switch to slot (0-based)
"""
import sys
import time
import hid

VID = 0x3434
PIDS = (0xD028, 0xD06F)          # receiver, mouse (wired/BT)
USAGE_PAGE = 0xFFC1
SHORT, SHORT_LEN = 0xB5, 20
LONG, LONG_LEN = 0xB3, 63


def open_device():
    for pid in PIDS:
        for d in hid.enumerate(VID, pid):
            if d["usage_page"] == USAGE_PAGE:
                dev = hid.device()
                dev.open_path(d["path"])
                return dev
    raise RuntimeError("Keychron config interface not found (is the mouse/receiver plugged in?)")


def send(dev, payload, report=SHORT, length=SHORT_LEN):
    buf = bytes(payload) + bytes(length - len(payload))
    n = dev.write(bytes([report]) + buf)
    if n < 0:
        raise RuntimeError(f"write failed: {dev.error()}")


def read_reply(dev, want_report, want_cmd, timeout_s=1.0):
    end = time.time() + timeout_s
    while time.time() < end:
        r = dev.read(64, 100)
        if r and r[0] == want_report and r[1] == want_cmd:
            return r[1:]
    return None


def active_slot(dev):
    send(dev, [0x06, 0x00], LONG, LONG_LEN)
    r = read_reply(dev, 0xB4, 0x06)
    if r is None:
        return None, None
    dpi = int.from_bytes(bytes(r[5:7]), "little")
    return r[1], dpi


def set_slot(dev, slot):
    send(dev, [0x0E, slot, 0x03])
    time.sleep(0.05)


if __name__ == "__main__":
    dev = open_device()
    try:
        if len(sys.argv) > 1:
            set_slot(dev, int(sys.argv[1]))
        slot, dpi = active_slot(dev)
        print(f"active slot: {slot}  (dpi {dpi})" if slot is not None else "no reply to state query")
    finally:
        dev.close()
