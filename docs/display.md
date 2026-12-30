# A display on the front of the computer

A small LED display in the case can show the title of the film or game that plays, and the time when nothing does.
Nobody needs one. The switch is off until somebody turns it on, and until then Media Center looks for no display and
opens no port.

## Turn it on

1. Connect the board over USB.
2. Open Settings, then **This computer**, and turn on **Front-panel display**.

**What works on this computer**, on the same page, says whether a display answers. It can take ten seconds to be found.
You can plug it in and out at any time. If another program has its port, Media Center tries again until the port is free.
On Linux your user may need access to serial ports, often through the group `dialout`.

The title goes away when the film or game ends. Steam and some other programs don't say when that is. Then the time
comes back once Media Center has been in front for three seconds. If you go back to the same game after that, the
display keeps showing the time.

## Build your own

The first display is a 32×8 LED matrix on an Arduino Micro. Any board that appears as a serial port on USB can do it, with
any size of display. The board does all the drawing and scrolling.

Media Center sends short lines of plain ASCII text, each ending in `\n`, at 115200 baud and with DTR on:

| Line | Meaning |
|---|---|
| `?` | Who are you? Answer `HPDEC 1` and a line break. |
| `T:Beneath a Steel Sky` | Show this title. It has at most 60 characters after `T:`. |
| `C:21:45` | Show this time. It is the local time with 24 hours. |

- The last `T:` or `C:` line comes again every 5 seconds. After 15 seconds without one, show something of your own.
- Send nothing but the answer to `?`. A board that doesn't give this answer gets no titles.
- Some boards, such as an Arduino Uno, start again whenever their port opens. The question is repeated for 4 seconds, so
  be ready to answer by then.
- Letters with accents arrive as plain ones, and other scripts are spelled in Latin letters.

### Another board

Media Center only opens ports with a USB ID that it knows, because opening a port can disturb another device. It knows
the Arduino Micro, `2A03:8037` and `2341:8037`. For another board, put its ID in `display.json` in the
[library folder](using.md):

```json
{"usb": ["2341:0043"]}
```

This one is an Arduino Uno. On Windows, the Device Manager shows the ID of yours in the properties of the port, under
**Details** and **Hardware Ids**, as `VID_2341&PID_0043`. Turn the switch off and on again afterwards.

Many boards and other devices share the ID of a common USB chip. If a device with a listed ID doesn't answer like a
display, it is left alone for a minute and then asked again. So don't list an ID that a tag reader or another device of
yours has, too.
