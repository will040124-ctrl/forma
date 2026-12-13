"""Three short original instrumental scores for the lyric stage.
Run with an output directory. Requires NumPy and SciPy. No sample libraries.
The cuts and rests are shared with resources/reels/*.ttml.
"""

from pathlib import Path
import sys
import numpy as np
from scipy import signal
from scipy.io import wavfile

SR = 48000
OUT = Path(sys.argv[1])
OUT.mkdir(exist_ok=True, parents=True)
rng = np.random.default_rng(33017)
mix = np.zeros((16 * SR, 2))


def time(length):
    return np.arange(round(length * SR)) / SR


def add(start, data, pan=0):
    k = round(start * SR)
    data = data[: len(mix) - k]
    v = (1 + pan) * np.pi / 4
    mix[k : k + len(data)] += data[:, None] * [np.cos(v), np.sin(v)]


def noise(t, lo, hi):
    a = signal.sosfilt(
        signal.butter(2, [lo, hi], fs=SR, output="sos", btype="bandpass"),
        rng.normal(size=len(t)),
    )
    return a / (a.std() + 1e-8)


def note(at, midi, dur, gain, voice="bell", pan=0):
    t = time(dur)
    f = 440 * 2 ** ((midi - 69) / 12)
    x = t * f * np.pi * 2
    attack = 0.002
    if voice == "bow":
        attack = 0.24
        y = (
            sum(
                np.sin(x * (1 + d) * h + 0.09 * h * np.sin(32 * t + pan) + h * 0.42)
                / h**1.55
                for d in (-0.0019, 0.0019)
                for h in range(1, 7)
            )
            * 0.5
        )
        y *= np.sin(np.pi * t / dur) ** 0.66
    elif voice == "bell":
        y = sum(
            np.sin(x * h) * w * np.exp(-t * rate)
            for h, w, rate in (
                (1, 1, 2.4),
                (2.008, 0.38, 3.7),
                (3.006, 0.16, 5),
                (5.12, 0.1, 6.75),
                (7.07, 0.078, 14),
            )
        )
        y += 0.075 * noise(t, 2200, 6200) * np.exp(-37 * t)
    elif voice == "bass":
        y = np.tanh(1.18 * np.sin(x + 0.33 * np.sin(2 * x)) + 0.2 * np.sin(3 * x))
        y *= np.exp(-t * 0.9) * (1 - 0.94 * np.exp(-t * 20))
    elif voice == "wire":
        phase = x + np.sin(2 * x) * 1.6 * np.exp(-t * 7)
        y = (
            np.sin(phase) + 0.16 * np.sin(phase * 2.007) + 0.11 * np.sin(phase * 4)
        ) * np.exp(-4.5 * t)
    else:
        y = sum(np.sin(x * k + np.sin(16 * t) * 0.24) / k for k in range(1, 8))
        y = np.tanh(1.6 * y) * np.exp(-t * 3.1)
    release = min(dur * 0.33, 0.085)
    add(
        at,
        y * gain * np.minimum(1, t / attack) * np.minimum(1, (dur - t) / release),
        pan,
    )


def drum(at, kind, gain, pan=0):
    t = time(0.45)
    if kind == "k":
        y = np.sin(2 * np.pi * (48 * t + 2.3 * (1 - np.exp(-60 * t)))) * np.exp(-10 * t)
        y = np.tanh(1.8 * y) + 0.13 * noise(t, 2400, 6700) * np.exp(-220 * t)
    elif kind == "s":
        y = np.sin(2 * np.pi * (169 * t + 0.43 * (1 - np.exp(-32 * t)))) * np.exp(
            -25 * t
        )
        y += noise(t, 1200, 8200) * (
            np.exp(-16 * t) + 0.37 * np.exp(-np.abs(t - 0.013) * 230)
        )
    else:
        y = noise(t, 6200, 14500) * np.exp(-t * (17 if kind == "o" else 67))
    add(
        at,
        y * gain * np.minimum(1, t / 0.00045) * np.minimum(1, (0.45 - t) / 0.039),
        pan,
    )


def air(at, dur, gain):
    t = time(dur)
    for p in [-0.82, 0.82]:
        add(at, noise(t, 460, 5000) * np.sin(t / dur * np.pi) ** 2 * gain, p)


def save(name, length, space, rest=None):
    n = length * SR
    master = mix[:n].copy()
    t = time(2.6)
    for i in (0, 1):
        tail = noise(t, 260, 5700) * np.exp(-t * 3.74) * np.minimum(1, t / 0.045)
        tail *= space / np.linalg.norm(tail)
        master[:, i] += signal.fftconvolve(master[:, i], tail)[:n]
    if rest:
        t = time(length)
        a, b = rest
        master *= np.clip(np.maximum(a - t, t - b) * 65, 0, 1)[:, None]
    master[-4800:] *= np.linspace(1, 0, 4800)[:, None]
    master = np.tanh(master * 1.18)
    master *= 0.86 / np.max(np.abs(master))
    wavfile.write(OUT / (name + ".wav"), SR, (master * 32767).astype(np.int16))
    mix.fill(0)


def roma():
    for at, chord, length in [
        (0, [38, 45, 57, 64, 65], 4.6),
        (4, [34, 41, 53, 60, 65], 3.2),
        (6, [36, 43, 52, 55, 62], 3),
        (8, [41, 48, 57, 60, 64], 4.5),
        (12, [38, 45, 53, 57, 64], 4),
    ]:
        for i, pitch in enumerate(chord):
            note(
                at + i * 0.029,
                pitch,
                length,
                0.185 if i < 2 else 0.099,
                "bow",
                (i - 2) * 0.29,
            )
        note(at, chord[0] + 12, 2.2, 0.3)
    for beat, pitch in [
        (0.5, 69),
        (1, 72),
        (1.5, 76),
        (2, 77),
        (3, 76),
        (3.5, 72),
        (4, 69),
        (4.5, 64),
        (6, 65),
        (6.5, 69),
        (7, 72),
        (7.5, 74),
        (8, 69),
        (9, 55),
        (10, 62),
        (11, 67),
        (12.25, 81),
        (14.5, 79),
        (15.5, 76),
        (16.25, 72),
        (18.5, 69),
        (19, 72),
        (20, 76),
        (21, 74),
    ]:
        note(beat * 2 / 3, pitch, 2.6, 0.203, pan=0.21)
        note(beat * 2 / 3 + 0.33, pitch - 12, 1.64, 0.056, pan=-0.61)
    air(3.46, 1.08, 0.024)
    air(6.6, 2.32, 0.026)
    air(11.4, 1.36, 0.016)
    save("Roma", 16, 0.54)


def sleeve():
    for step, chord in enumerate(
        [
            [46, 53, 57, 60, 65],
            [43, 50, 53, 57, 62],
            [41, 48, 52, 55, 60],
            [45, 52, 55, 60, 62],
            [46, 53, 57, 60, 65],
            [41, 48, 55, 57, 60],
        ]
    ):
        start = step * 2
        for t in [0, 0.75, 1.25] if step != 1 else [0, 0.75]:
            drum(start + t, "k", 0.334)
            note(start + t, chord[0] - 12, 0.47, 0.28, "bass")
        for k in (0.5, 1.5):
            if step == 1 and k > 1:
                continue
            drum(start + k, "s", 0.116, -0.17)
        for k in range(8):
            if step == 1 and k > 5:
                break
            drum(
                start + 0.25 * k + 0.012 * (k % 2),
                "h",
                0.043 if k % 2 else 0.021,
                0.42 * (-1) ** k,
            )
        for i, n in enumerate(chord[1:]):
            note(start + 0.126 + i * 0.027, n, 1.28, 0.125, "wire", -0.36 + i * 0.17)
            if step != 1:
                note(start + 1.38 + i * 0.018, n, 0.49, 0.072, "wire", 0.36 - i * 0.14)
    for t, n in zip(
        [
            0.125,
            0.75,
            2,
            2.25,
            2.75,
            3,
            4,
            4.375,
            4.75,
            5.25,
            5.5,
            6.125,
            6.5,
            7,
            7.75,
            9,
            9.375,
            9.75,
            10.25,
            10.75,
        ],
        [
            72,
            77,
            74,
            72,
            69,
            65,
            72,
            74,
            77,
            81,
            84,
            79,
            76,
            72,
            67,
            69,
            72,
            77,
            79,
            77,
        ],
    ):
        note(t, n, 0.95, 0.215, "bell", 0.15)
    air(2.13, 1.55, 0.034)
    air(4, 1.94, 0.021)
    save("Sleeve", 12, 0.215, (3.75, 4))


def mad():
    for bar, root in enumerate([33, 29, 31, None, 28, 33, 29, 31]):
        at = 1.5 * bar
        if root is None:
            note(at + 0.01, 76, 0.43, 0.132, "wire")
            air(5.49, 0.51, 0.049)
            continue
        for i in [0, 3, 6] if bar % 2 == 0 else [0, 2, 5, 7]:
            t = at + 0.1875 * i
            drum(t, "k", 0.48)
            note(t, root if i != 7 else root + 12, 0.33, 0.483, "bass")
        for i in [2, 6]:
            drum(at + i * 0.1875, "s", 0.164)
        for i in range(8):
            drum(
                at + i * 0.1875,
                "o" if i == 3 else "h",
                0.039 if i % 2 else 0.027,
                (-1) ** i * 0.5,
            )
            if bar == 4 and i >= 4:
                drum(at + (i + 0.5) * 0.1875, "s", 0.037 + i * 0.008)
        for i in [0, 3, 4]:
            for delta in [12, 19, 24]:
                note(
                    at + i * 0.1875,
                    root + delta,
                    0.265,
                    0.118,
                    "saw",
                    -0.64 if delta == 19 else 0.64,
                )
    for at, m in zip(
        [
            0.09,
            0.375,
            0.75,
            0.938,
            1.5,
            1.875,
            2.063,
            3,
            3.1875,
            3.5625,
            3.75,
            3.9375,
            6,
            6.375,
            6.75,
            7.5,
            7.875,
            9,
            9.375,
            9.75,
            10.5,
            10.6875,
            10.875,
            11.25,
        ],
        [
            76,
            76,
            72,
            69,
            72,
            71,
            69,
            71,
            72,
            74,
            76,
            79,
            71,
            74,
            80,
            81,
            76,
            77,
            76,
            72,
            74,
            76,
            79,
            81,
        ],
    ):
        note(at, m, 0.51, 0.17, "wire")
        if at >= 7.5:
            note(at, m - 12, 0.41, 0.141, "saw")
        if at < 3.9 or at >= 6:
            note(at + 0.28125, m, 0.32, 0.055, "wire", 0.65)
    air(7.18, 0.88, 0.063)
    save("Break", 12, 0.127, (4.478, 4.503))


roma()
sleeve()
mad()
