"""Generate a small HiFi test library: varied formats/rates, CJK tags, embedded art.

Usage: python -X utf8 scripts/gen-hifi-testlib.py [out_dir]
Requires: ffmpeg, numpy, soundfile, Pillow.
"""
import os
import subprocess
import sys

import numpy as np
import soundfile as sf
from PIL import Image, ImageDraw

OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join("target", "hifi-testlib")
os.makedirs(OUT, exist_ok=True)

ALBUMS = {
    "近海": (34, 58, 92),
    "夜航": (28, 34, 48),
    "回声": (52, 44, 60),
    "白昼实验": (72, 66, 54),
}


def cover(album, base):
    path = os.path.join(OUT, f"cover_{album}.png")
    img = Image.new("RGB", (600, 600), base)
    d = ImageDraw.Draw(img)
    for i in range(24):
        t = i / 24.0
        r = int(300 - 260 * t)
        shade = tuple(min(255, int(c + 90 * (1 - t))) for c in base)
        d.ellipse([300 - r, 300 - r, 300 + r, 300 + r], outline=shade, width=3)
    for i in range(0, 600, 40):
        shade = tuple(min(255, c + 26) for c in base)
        d.line([(i, 0), (600, 600 - i)], fill=shade, width=1)
    img.save(path)
    return path


def synth(seconds, rate, root, progression):
    n = int(seconds * rate)
    t = np.arange(n) / rate
    out = np.zeros(n, dtype=np.float64)
    seg = n // len(progression)
    for k, chord in enumerate(progression):
        s, e = k * seg, min(n, (k + 1) * seg)
        tt = t[s:e] - t[s]
        env = np.minimum(1.0, tt / 0.08) * np.exp(-tt * 0.55)
        block = np.zeros(e - s)
        for interval in chord:
            f = root * (2 ** (interval / 12.0))
            for h, amp in ((1, 1.0), (2, 0.34), (3, 0.16), (4, 0.07)):
                block += amp * np.sin(2 * np.pi * f * h * tt) * env
        out[s:e] += block
    delay = int(0.011 * rate)
    left = out.copy()
    right = np.concatenate([np.zeros(delay), out[:-delay]]) * 0.9
    peak = max(np.abs(left).max(), np.abs(right).max(), 1e-9)
    left, right = left / peak * 0.72, right / peak * 0.72
    return np.stack([left, right], axis=1)


TRACKS = [
    ("潮汐线", "苏野", "近海", 1, 44100, "flac", "PCM_16", 26, 220.0,
     [[0, 4, 7], [-3, 2, 5], [-5, 0, 4], [-1, 2, 7]]),
    ("慢速城", "林岸", "夜航", 2, 96000, "flac", "PCM_24", 24, 174.58,
     [[0, 3, 7], [5, 8, 12], [-2, 3, 7], [3, 7, 10]]),
    ("玻璃雨", "北岛电台", "回声", 3, 192000, "wav", "PCM_24", 22, 261.63,
     [[0, 7, 12], [2, 7, 11], [-3, 4, 9], [0, 5, 9]]),
    ("盐与光", "陈墨", "白昼实验", 4, 44100, "mp3", None, 25, 196.0,
     [[0, 4, 7], [7, 11, 14], [-5, -1, 2], [2, 5, 9]]),
    ("纬度 31", "苏野", "近海", 5, 48000, "flac", "PCM_24", 23, 293.66,
     [[0, 5, 9], [-4, 0, 3], [3, 7, 10], [-2, 2, 5]]),
    ("深水信号", "北岛电台", "回声", 6, 48000, "m4a", None, 28, 146.83,
     [[0, 3, 10], [-4, 3, 8], [5, 8, 15], [-2, 5, 10]]),
]

for title, artist, album, idx, rate, fmt, subtype, secs, root, prog in TRACKS:
    wav = os.path.join(OUT, f"_tmp_{idx}.wav")
    data = synth(secs, rate, root, prog)
    sf.write(wav, data, rate, subtype="PCM_24" if fmt != "mp3" else "PCM_16")
    art = cover(album, ALBUMS[album])
    dest = os.path.join(OUT, f"{idx:02d} - {artist} - {title}.{fmt}")
    cmd = ["ffmpeg", "-y", "-loglevel", "error", "-i", wav]
    # WAV has no attached-picture convention; the other containers do.
    if fmt != "wav":
        cmd += ["-i", art, "-map", "0:a", "-map", "1:v", "-c:v", "png",
                "-disposition:v", "attached_pic"]
    if fmt == "flac":
        cmd += ["-c:a", "flac", "-sample_fmt", "s32" if subtype == "PCM_24" else "s16",
                "-bits_per_raw_sample", "24" if subtype == "PCM_24" else "16"]
    elif fmt == "wav":
        cmd += ["-c:a", "pcm_s24le"]
    elif fmt == "mp3":
        cmd += ["-c:a", "libmp3lame", "-b:a", "320k", "-id3v2_version", "3"]
    elif fmt == "m4a":
        cmd += ["-c:a", "aac", "-b:a", "256k"]
    cmd += ["-metadata", f"title={title}", "-metadata", f"artist={artist}",
            "-metadata", f"album={album}", "-metadata", f"track={idx}",
            "-metadata", "genre=Ambient", dest]
    subprocess.run(cmd, check=True)
    os.remove(wav)
    print(f"{os.path.basename(dest)}  {rate} Hz  {subtype or 'lossy'}")

print("library:", OUT)