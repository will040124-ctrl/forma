"""Original miniature for Forma's native 30 s lyric-stage sample.
Generate a stereo master with Python, NumPy and SciPy. No samples or network.
The same 72 bpm cue points are used in resources/monet/summer.ttml.
"""

from pathlib import Path
import sys
import numpy as np
from scipy import signal
from scipy.io import wavfile

RATE = 48000
BEAT = 60 / 72
N = RATE * 30
rng = np.random.default_rng(4217)
stereo = np.zeros((N, 2))
t = np.arange(N) / RATE


def freq(note):
    return 440 * 2 ** ((note - 69) / 12)


def band(y, lo, hi):
    sos = signal.butter(2, [lo, hi], btype="band", fs=RATE, output="sos")
    return signal.sosfilt(sos, y)


def pan(y, start, side):
    p = (1 + side) * np.pi / 4
    k = int(start * RATE)
    y = y[: N - k]
    stereo[k : k + len(y)] += y[:, None] * np.array([np.cos(p), np.sin(p)])


def key(beat, note, strength=0.5, hold=2.2, chime=False):
    """Felt hammer, slightly stretched partials and sympathetically beating strings."""
    f = freq(note)
    on = max(0, beat * BEAT)
    z = t[: int((hold + 3.5) * RATE)]
    a = np.zeros_like(z)
    bright = np.clip((note - 36) / 48, 0, 1)
    b = 0.000082 + 0.00021 * bright**3
    contact = 0.005 + 0.006 * (1 - bright)
    fade = (1 - np.exp(-z / contact)) * np.exp(-np.maximum(z - hold, 0) * 2.3)
    harmonics = [1, 0.31, 0.125, 0.061, 0.045, 0.018, 0.011, 0.009, 0.006, 0.004]
    if chime:
        harmonics = [1, 0.12, 0.025, 0.044, 0.013]
    for h, vol in enumerate(harmonics, 1):
        freq_h = 2 * np.pi * f * h * np.sqrt(1.0 + b * h * h)
        fall = (0.38 + 0.55 * bright) * (1 + 0.28 * (h - 1) ** 1.3)
        if chime:
            fall *= 0.47
        phi = rng.uniform(-0.2, 0.2)
        v = np.sin(freq_h * z + phi)
        if h <= 4:
            v = 0.63 * v + 0.37 * np.sin(freq_h * (1.00075 + 0.00013 * h) * z + phi)
        a += vol * v * np.exp(-z * fall)
    felt = band(rng.standard_normal(len(z)), 400, 3800) * np.exp(-z * 44)
    amp = 0.133 * (0.72 + 0.44 * bright) * strength
    pan(amp * (a + 0.063 * felt) * fade, on, np.clip((note - 60) * 0.012, -0.42, 0.39))


def string(beat, note, length, strength):
    z = t[: int((length * BEAT + 1.65) * RATE)]
    env = np.minimum(1, z / 0.73) ** 1.8 * np.exp(-np.maximum(z - length * BEAT, 0) * 1.82)
    env *= 0.85 + 0.15 * np.sin(z * 3.34)
    for side in [-0.48, 0.47]:
        y = np.zeros_like(z)
        for j in [-1, 0, 1]:
            vibrato = 0.0021 * np.sin(2 * np.pi * (4.74 + j * 0.22) * z + 1.38 * j + side)
            pitch = 1 + j * 0.00149 + side * 0.0012 + vibrato
            phase = 2 * np.pi * freq(note) * np.cumsum(pitch) / RATE + rng.random() * 6.28
            for h, w in enumerate([1, 0.285, 0.133, 0.074, 0.027, 0.012], 1):
                y += w * np.sin(h * phase + side * h)
        pan(0.0098 * strength * y * env, beat * BEAT, side)


# Slow compound pulse. The bloom at beat 15 falls exactly on the brass pin.
for beat, notes in [
    (0, [37, 56, 60, 65]),
    (3, [39, 56, 63]),
    (6, [46, 53, 61, 68]),
    (9, [44, 55, 60, 65]),
    (12, [42, 56, 61, 65]),
    (15, [44, 51, 58, 63]),
    (18, [46, 53, 60, 65]),
    (21, [42, 53, 58, 61]),
    (24, [39, 54, 61, 65]),
    (27, [44, 51, 61]),
    (30, [37, 56, 63, 65]),
]:
    for k, note in enumerate(notes):
        key(
            beat + [0, 0.48, 1.04, 1.52][k] + rng.uniform(-0.017, 0.017),
            note,
            [0.39, 0.25, 0.21, 0.16][k] * (0.65 if beat in (15, 27, 30) else 1.0),
            2.4,
        )

# Sung entries and the spaces between them.
for beat, note, velocity, hold in [
    (0.67, 68, 0.23, 2),
    (2, 77, 0.57, 1.46),
    (3, 75, 0.59, 1.8),
    (4.49, 72, 0.24, 1.25),
    (5.02, 68, 0.22, 0.92),
    (6.56, 65, 0.16, 0.8),
    (7.44, 68, 0.28, 1.0),
    (8, 72, 0.53, 1.0),
    (9, 73, 0.64, 1.2),
    (10, 72, 0.45, 0.66),
    (10.5, 70, 0.37, 0.72),
    (11, 68, 0.58, 2.5),
    (13, 65, 0.18, 1.34),
    (14.46, 73, 0.25, 0.92),
    (15, 80, 0.41, 2.86),
    (15.49, 77, 0.18, 2),
    (16.98, 70, 0.17, 1.6),
    (18, 73, 0.54, 1.45),
    (19, 72, 0.62, 2.0),
    (21, 70, 0.51, 1.0),
    (22, 68, 0.58, 1.1),
    (23, 65, 0.56, 2.3),
    (24.51, 63, 0.26, 1.74),
    (25.44, 65, 0.18, 0.82),
    (26.02, 68, 0.19, 1.5),
    (28, 77, 0.56, 2.76),
    (29.49, 75, 0.27, 2.0),
    (30, 73, 0.46, 3.0),
    (31.03, 68, 0.21, 2.23),
    (32.52, 72, 0.105, 1.9),
]:
    key(beat, note, velocity, hold)
key(15, 89, 0.102, 2.9, True)
key(28.02, 89, 0.079, 2.34, True)
for beat, note, length, level in [
    (1, 49, 4.6, 0.52),
    (1.3, 68, 4.9, 0.16),
    (4.5, 60, 3.7, 0.26),
    (6, 46, 4.4, 0.36),
    (8.7, 53, 3.42, 0.44),
    (9.9, 68, 2.4, 0.29),
    (11.4, 49, 3.7, 0.58),
    (12.04, 61, 2.86, 0.49),
    (12.4, 65, 2.65, 0.31),
    (14.65, 56, 3.14, 0.46),
    (15.1, 72, 3.1, 0.17),
    (17.82, 53, 3.1, 0.67),
    (18.05, 60, 3.22, 0.44),
    (19.9, 65, 4.0, 0.28),
    (20.81, 54, 2.8, 0.38),
    (21.3, 49, 3.07, 0.52),
    (23.8, 51, 2.71, 0.35),
    (24.07, 61, 1.83, 0.31),
    (27.32, 56, 3.0, 0.36),
    (28, 63, 2.87, 0.24),
    (29.84, 49, 2.5, 0.39),
    (30, 65, 2.0, 0.18),
]:
    string(beat, note, length, level)
# Low-passed reflections. Use different early reflections for each channel.
dry = stereo.copy()
for i in range(2):
    z = t[: int(RATE * 3.2)]
    tail = band(rng.standard_normal(len(z)), 90, 5200)
    tail *= np.exp(-2.86 * z) * (1.0 - np.exp(-z * 14.0))
    tail *= 0.173 / np.linalg.norm(tail)
    for delay, level in [(0.027, 0.117), (0.053, 0.092), (0.096, 0.071), (0.193, 0.059)]:
        tail[int((delay + rng.uniform(-0.004, 0.004)) * RATE)] += level
    stereo[:, i] += signal.fftconvolve(dry[:, i] + 0.32 * dry[:, 1 - i], tail)[:N]
# Wind through leaves, a brief lift at the cut, and three distant swallows.
for i in range(2):
    noise = rng.standard_normal(N)
    air = (
        0.0017
        + 0.0036 * np.exp(-(((t - 5.95) / 1.2) ** 2))
        + 0.0032 * np.exp(-(((t - 12.38) / 0.57) ** 2))
        + 0.0028 * np.exp(-(((t - 15.3) / 2.16) ** 2))
        + 0.0031 * np.exp(-(((t - 22.47) / 0.94) ** 2))
    )
    stereo[:, i] += (
        air
        * (band(noise, 420, 3600) + 0.98 * band(noise, 118, 485))
        * (1 + 0.19 * np.sin(t * 3.61 + i))
    )
for start, k, level, side in [
    (1.13, 1, 0.0012, -0.51),
    (1.42, 1.17, 0.001, 0.12),
    (25.68, 0.95, 0.0011, 0.46),
    (26.22, 1.16, 0.00095, 0.26),
]:
    z = t[: int(0.175 * RATE)]
    cycle = 2 * np.pi * k * np.cumsum(2520 + 530 * np.sin(z * 26) - 1960 * z) / RATE
    pan(
        (np.sin(cycle) + 0.09 * np.sin(2 * cycle)) * np.sin(z * np.pi / 0.175) ** 2 * level,
        start,
        side,
    )
stereo *= np.clip(t / 0.46, 0, 1)[:, None]
stereo *= np.sin(np.clip((30 - t) / 2.75, 0, 1) * np.pi / 2)[:, None] ** 2
stereo = np.tanh(2.42 * stereo)
stereo *= 0.748 / np.max(np.abs(stereo))
out = Path(sys.argv[1]) if len(sys.argv) > 1 else Path("summer.wav")
out.parent.mkdir(parents=True, exist_ok=True)
wavfile.write(out, RATE, np.rint(stereo * 32767).astype(np.int16))
