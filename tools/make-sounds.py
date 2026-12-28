#!/usr/bin/env python3
"""Makes the sounds of the themes from sums of waves. Nothing here is a recording.

Needs numpy and ffmpeg. Writes godot/addons/media_ui/sounds/<set>/<sound>.ogg:

    tools/make-sounds.py
"""

import pathlib
import subprocess

import numpy as np

RATE = 48000
OUT = pathlib.Path(__file__).parent.parent / "godot/addons/media_ui/sounds"
# The loudest moment of each sound, in decibels below the most a file can hold. What is heard often
# is quiet.
PEAKS = {"move": -20, "stop": -20, "ok": -14, "back": -16, "play": -9, "intro": -8}


def time(seconds):
    return np.arange(int(seconds * RATE)) / RATE


def note(name):
    """The frequency of a note such as `A4` or `C#5`."""
    steps = {"C": -9, "D": -7, "E": -5, "F": -4, "G": -2, "A": 0, "B": 2}
    half = steps[name[0]] + ("#" in name) + 12 * (int(name[-1]) - 4)
    return 440.0 * 2 ** (half / 12)


def leave(sound):
    """Lets the last third go to nothing. A sound that is cut off clicks."""
    count = len(sound) // 3
    sound[-count:] *= np.cos(np.linspace(0, np.pi / 2, count)) ** 2
    return sound


def tone(frequency, seconds, partials=((1, 1.0),), attack=0.004, fall=6.0, glide=1.0, detune=0.0):
    """One note that fades. `glide` is what its frequency ends at, as a share of where it starts."""
    t = time(seconds)
    bend = glide ** np.clip(t / (seconds * 0.35), 0, 1)
    sound = np.zeros_like(t)
    for shift in (-detune, detune) if detune else (0.0,):
        phase = 2 * np.pi * np.cumsum(frequency * (1 + shift) * bend) / RATE
        for multiple, share in partials:
            # High partials die first, as in anything that is struck.
            sound += share * np.sin(multiple * phase) * np.exp(-t * (multiple - 1) * 2.0)
    swell = np.clip(t / attack, 0, 1)
    swell = swell * swell * (3 - 2 * swell)
    return leave(sound * swell * np.exp(-t * fall))


def pad(frequencies, seconds, rise, partials=((1, 1.0), (2, 0.35), (3, 0.12)), detune=0.0025):
    """A chord that swells and leaves again."""
    t = time(seconds)
    shape = np.sin(np.pi * np.clip(t / (2 * rise), 0, 0.5)) ** 2
    shape = shape * np.where(t > rise, np.exp(-(t - rise) * 2.4), 1.0)
    chord = sum(tone(f, seconds, partials, rise / 2, 0.0, detune=detune) for f in frequencies)
    return chord * shape


def air(seconds, low, high, fall=20.0, rise=0.002, seed=1):
    """Noise between two frequencies."""
    count = int(seconds * RATE)
    noise = np.fft.rfft(np.random.default_rng(seed).standard_normal(count))
    at = np.fft.rfftfreq(count, 1 / RATE)
    noise *= 1 / (1 + (low / np.maximum(at, 1.0)) ** 4) / (1 + (at / high) ** 4)
    noise = np.fft.irfft(noise, count)
    t = time(seconds)
    return leave(noise / np.abs(noise).max() * np.clip(t / rise, 0, 1) * np.exp(-t * fall))


def mix(*parts):
    """Adds sounds that each start at their own moment: `(seconds, share, sound)`."""
    end = max(int(start * RATE) + len(sound) for start, _, sound in parts)
    result = np.zeros(end)
    for start, share, sound in parts:
        first = int(start * RATE)
        result[first : first + len(sound)] += share * sound
    return result


def room(sound, seconds, amount, seed):
    """Two different echoes of a soft room, for the left and the right."""
    sides = []
    for side in (0, 1):
        tail = air(seconds, 200, 5000, fall=5.0 / seconds, seed=seed + side)
        size = len(sound) + len(tail)
        wet = np.fft.irfft(np.fft.rfft(sound, size) * np.fft.rfft(tail, size), size)
        dry = np.concatenate([sound, np.zeros(len(tail))])
        sides.append(dry / np.abs(sound).max() + amount * wet / np.abs(wet).max())
    return np.stack(sides, 1)


GLASS = ((1, 1.0), (2.76, 0.25), (5.4, 0.08))
BELL = ((1, 1.0), (2, 0.4), (3, 0.18), (4.2, 0.08))
WOOD = ((1, 1.0), (3.93, 0.3), (9.2, 0.06))
WARM = ((1, 1.0), (2, 0.5), (3, 0.33), (4, 0.2), (5, 0.12))
ROUND = ((1, 1.0), (2, 0.12))


def arpeggio(names, step, seconds, partials, fall, attack=0.004):
    return [
        (step * index, 1.0, tone(note(name), seconds, partials, attack, fall))
        for index, name in enumerate(names)
    ]


def glow():
    """Airy and bright."""
    return {
        "move": tone(note("E5"), 0.09, ROUND, 0.006, 45),
        "stop": tone(note("E4"), 0.10, ROUND, 0.006, 45, 0.9),
        "ok": mix(*arpeggio(["B4", "F#5"], 0.055, 0.32, GLASS, 13)),
        "back": mix(*arpeggio(["F#5", "B4"], 0.055, 0.26, GLASS, 16)),
        "play": room(
            mix(
                (0, 0.30, pad([note(n) for n in ("B2", "F#3", "D#4")], 1.6, 0.45)),
                (0, 0.10, air(0.6, 1500, 7000, 3.0, 0.45, 3)),
                (0.12, 0.8, mix(*arpeggio(["B4", "D#5", "F#5", "B5"], 0.085, 0.9, GLASS, 5))),
            ), 0.9, 0.35, 11),
        "intro": room(
            mix(
                (0, 0.45, pad([note(n) for n in ("E2", "B2", "G#3", "D#4")], 2.6, 1.1)),
                (0, 0.10, air(1.6, 800, 5000, 1.2, 1.1, 5)),
                (0.95, 0.7, mix(*arpeggio(["E5", "G#5", "B5", "D#6"], 0.11, 1.4, GLASS, 3.5))),
            ), 1.2, 0.45, 13),
    }


def deep():
    """Low and soft, with a hum below."""
    return {
        "move": mix((0, 1, tone(210, 0.07, ROUND, 0.003, 55, 0.8)), (0, 0.2, air(0.03, 900, 3000, 130))),
        "stop": tone(120, 0.12, ROUND, 0.004, 35, 0.8),
        "ok": mix((0, 1, tone(260, 0.22, ROUND, 0.005, 17, 1.7)), (0.05, 0.4, tone(note("A5"), 0.2, ROUND, 0.004, 22))),
        "back": tone(440, 0.20, ROUND, 0.005, 19, 0.55),
        "play": room(
            mix(
                (0, 1.0, tone(55, 1.5, ((1, 1.0), (2, 0.5), (3, 0.2)), 0.05, 2.6)),
                (0, 0.25, air(0.9, 300, 2500, 2.5, 0.35, 7)),
                (0.18, 0.4, pad([note(n) for n in ("A3", "E4", "B4")], 1.3, 0.25)),
            ), 0.8, 0.25, 21),
        "intro": room(
            mix(
                (0, 0.9, tone(41.2, 2.6, ((1, 1.0), (2, 0.7), (3, 0.3)), 0.7, 0.9)),
                (0, 0.18, air(1.8, 200, 1800, 1.0, 1.2, 9)),
                (0.75, 0.55, pad([note(n) for n in ("E3", "B3", "F#4", "G#4")], 1.9, 0.5)),
                (1.15, 0.30, tone(note("B5"), 1.2, BELL, 0.02, 3.5)),
            ), 1.2, 0.35, 23),
    }


def snap():
    """Short and playful, as if made of small plastic parts."""
    tick = air(0.02, 2500, 9000, 260, 0.0005, 31)
    return {
        "move": mix((0, 0.5, tick), (0, 1, tone(1250, 0.03, ROUND, 0.001, 150))),
        "stop": mix((0, 1, tone(300, 0.05, ROUND, 0.002, 80)), (0.05, 0.8, tone(260, 0.05, ROUND, 0.002, 80))),
        "ok": mix((0, 0.4, tick), (0, 0.8, tone(note("G5"), 0.08, ROUND, 0.002, 45)), (0.06, 1, tone(note("D6"), 0.14, ROUND, 0.002, 30))),
        "back": mix((0, 0.4, tick), (0, 0.8, tone(note("D6"), 0.07, ROUND, 0.002, 50)), (0.055, 1, tone(note("G5"), 0.12, ROUND, 0.002, 34))),
        "play": room(
            mix((0, 0.3, tick), *arpeggio(["G4", "D5", "G5", "B5", "D6"], 0.07, 0.6, BELL, 8, 0.002)),
            0.4, 0.18, 33),
        "intro": room(
            mix(
                *arpeggio(["C5", "G5", "E5", "A5"], 0.13, 0.5, BELL, 8, 0.002),
                (0.56, 1.1, mix(*arpeggio(["C5", "E5", "G5", "C6"], 0.0, 1.0, BELL, 4.5, 0.003))),
                (0.56, 0.3, tick),
            ), 0.6, 0.2, 35),
    }


def pulse():
    """Warm, like an old synthesizer in a dark room."""
    return {
        "move": tone(note("D4"), 0.07, WARM, 0.004, 48),
        "stop": tone(note("D3"), 0.10, WARM, 0.005, 36),
        "ok": mix(*arpeggio(["D4", "A4"], 0.045, 0.24, WARM, 16)),
        "back": mix(*arpeggio(["A4", "D4"], 0.045, 0.22, WARM, 18)),
        "play": room(
            mix(
                (0, 0.7, pad([note(n) for n in ("D2", "A2", "D3", "F#3")], 1.7, 0.5, WARM)),
                (0.42, 0.8, mix(*arpeggio(["A4", "D5"], 0.10, 0.9, WARM, 5, 0.01))),
            ), 0.8, 0.3, 41),
        "intro": room(
            mix(
                (0, 0.6, pad([note(n) for n in ("D2", "A2", "E3")], 2.4, 0.9, WARM)),
                (0.8, 0.6, pad([note(n) for n in ("F#3", "A3", "E4")], 1.8, 0.45, WARM)),
                (1.3, 0.35, tone(note("D5"), 1.2, BELL, 0.03, 3)),
            ), 1.2, 0.4, 43),
    }


def wood():
    """A few wooden bars."""
    return {
        "move": tone(note("G4"), 0.12, WOOD, 0.002, 38),
        "stop": tone(note("G3"), 0.14, WOOD, 0.002, 34),
        "ok": mix(*arpeggio(["G4", "C5"], 0.07, 0.35, WOOD, 13, 0.002)),
        "back": mix(*arpeggio(["C5", "G4"], 0.07, 0.30, WOOD, 15, 0.002)),
        "play": room(mix(*arpeggio(["C4", "G4", "C5", "E5", "G5"], 0.09, 0.8, WOOD, 6, 0.002)), 0.6, 0.25, 51),
        "intro": room(
            mix(
                *arpeggio(["C4", "E4", "G4", "B4", "D5", "G5"], 0.15, 1.1, WOOD, 4.5, 0.002),
                (0.0, 0.25, pad([note(n) for n in ("C3", "G3")], 2.2, 0.9)),
            ), 1.0, 0.3, 53),
    }


def finish(sound, peak):
    """Sets the loudness, and ends in silence without a click."""
    if sound.ndim == 1:
        sound = sound[:, None]
    sound = sound - sound.mean(0)
    heard = np.nonzero(np.abs(sound).max(1) > np.abs(sound).max() * 0.0005)[0]
    sound = sound[: heard[-1] + 1]
    ends = min(len(sound) // 4, int(0.03 * RATE))
    sound[-ends:] *= np.linspace(1, 0, ends)[:, None] ** 2
    starts = int(0.001 * RATE)
    sound[:starts] *= np.linspace(0, 1, starts)[:, None]
    return sound / np.abs(sound).max() * 10 ** (peak / 20)


def write(path, sound):
    path.parent.mkdir(parents=True, exist_ok=True)
    encoder = ["ffmpeg", "-v", "error", "-y", "-f", "f32le", "-ar", str(RATE),
               "-ac", str(sound.shape[1]), "-i", "-", "-map_metadata", "-1", "-fflags", "+bitexact",
               "-flags:a", "+bitexact", "-c:a", "libvorbis", "-q:a", "5", str(path)]
    subprocess.run(encoder, input=sound.astype("<f4").tobytes(), check=True)


if __name__ == "__main__":
    for make in (glow, deep, snap, pulse, wood):
        for name, sound in make().items():
            write(OUT / make.__name__ / f"{name}.ogg", finish(sound, PEAKS[name]))
