"""An Xbox controller for the virtual machine, or with `remote` the receiver of a Media Center remote. Reads button
names from /run/controller or /run/remote and presses them."""

import fcntl
import os
import struct
import sys
import time

KEY, AXIS = 1, 3
BUTTONS = {"ok": 0x130, "back": 0x131, "x": 0x133, "y": 0x134, "lb": 0x136, "rb": 0x137,
           "view": 0x13A, "menu": 0x13B, "home": 0x13C, "left-stick": 0x13D, "right-stick": 0x13E}
HAT_X, HAT_Y = 0x10, 0x11
DIRECTIONS = {"up": (HAT_Y, -1), "down": (HAT_Y, 1), "left": (HAT_X, -1), "right": (HAT_X, 1)}
STICKS = {0: 32767, 1: 32767, 3: 32767, 4: 32767, 2: 255, 5: 255, HAT_X: 1, HAT_Y: 1}
# From linux/uinput.h.
CREATE, SETUP, SETUP_AXIS = 0x5501, 0x405C5503, 0x401C5504
ALLOW_TYPE, ALLOW_KEY = 0x40045564, 0x40045565
PLACE = "/run/controller"
# An Xbox 360 controller on USB.
LOOKS = (3, 0x045E, 0x028E, 0x110, b"Microsoft X-Box 360 pad", 0)
if sys.argv[1:] == ["remote"]:
    BUTTONS = {"green": 226, "ok": 28, "back": 1, "up": 103, "down": 108, "left": 105, "right": 106}
    DIRECTIONS, STICKS = {}, {}
    PLACE = "/run/remote"
    LOOKS = (3, 0x0471, 0x0815, 0x100, b"Media Center Ed. eHome Infrared Remote Transceiver (0471:0815)", 0)

device = os.open("/dev/uinput", os.O_WRONLY)


def send(kind, code, value):
    os.write(device, struct.pack("llHHi", 0, 0, kind, code, value))
    os.write(device, struct.pack("llHHi", 0, 0, 0, 0, 0))


for kind in (KEY, AXIS):
    fcntl.ioctl(device, ALLOW_TYPE, kind)
for button in BUTTONS.values():
    fcntl.ioctl(device, ALLOW_KEY, button)
for axis, most in STICKS.items():
    least = 0 if most == 255 else -most
    fcntl.ioctl(device, SETUP_AXIS, struct.pack("HHiiiiii", axis, 0, 0, least, most, 0, 0, 0))
fcntl.ioctl(device, SETUP, struct.pack("HHHH80sI", *LOOKS))
fcntl.ioctl(device, CREATE)
time.sleep(3)
os.mkfifo(PLACE)
while True:
    with open(PLACE) as asked:
        names = asked.read().split()
    for name in names:
        if name in DIRECTIONS:
            axis, way = DIRECTIONS[name]
            send(AXIS, axis, way)
            time.sleep(0.1)
            send(AXIS, axis, 0)
        else:
            send(KEY, BUTTONS[name], 1)
            time.sleep(1.2 if name == "home" else 0.1)
            send(KEY, BUTTONS[name], 0)
        time.sleep(0.4)
