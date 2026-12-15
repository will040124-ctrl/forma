"""Original instrumental scores for the lyric stage.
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


def first_light(waltz=False):
    """Same 96 two-second bars and lyrics, in 4/4 at 120 or 3/4 at 90 BPM."""
    global mix
    mix = np.zeros((192 * SR, 2))
    hook = ["把边界", "撞成黎明", "再等一秒", "天就亮了"]
    scenes = [
        (16, "Verse", ["沿着最后一班电车", "去找天亮以前的海", "楼群还在梦里", "风翻过旧站牌", "我把车票折成小船", "让它先出发"]),
        (40, "Pre-Chorus", ["听见远处的钟", "在胸口倒数"]),
        (48, "Chorus", hook),
        (72, "Verse", ["广告牌背后的光", "漏进无人的车厢", "玻璃倒映的城", "被一条线分开", "谁在隧道的另一端", "轻轻敲了两下"]),
        (96, "Pre-Chorus", ["列车掠过海堤", "呼吸追上节拍"]),
        (104, "Chorus", hook),
        (120, "Bridge", ["风停了", "车门打开", "请留一点安静", "让旧的夜退潮", "我轻轻抬起手", "接住那一束光"]),
        (152, "Chorus", hook),
        (168, "Outro", ["第一班车驶过", "潮水擦亮了站台", "你的影子", "和我一样长", "天亮了"]),
    ]
    tt = ['<tt xmlns="http://www.w3.org/ns/ttml" xml:lang="zh-Hans"><body dur="192s">']
    for start, part, lines in scenes:
        tt.append(f'<div songPart="{part}">')
        for i, text in enumerate(lines):
            at = start + 4 * i
            onset = [at + k * (6 // max(1, len(text)-1)) * .5 for k in range(len(text))]
            if len(text) >= 8:
                onset = [at + j * .25 for j in (0, 2, 3, 5, 6, 8, 10, 12)[:len(text)]]
            onset.append(at + 3.85)
            spans = ''.join(f'<span begin="{a}s" end="{b}s">{c}</span>'
                            for a, b, c in zip(onset, onset[1:], text))
            tt.append(f'<p begin="{at}s" end="{onset[-1]}s">{spans}</p>')
        tt.append('</div>')
    name = "FirstLightWaltz" if waltz else "FirstLight"
    (OUT / (name + ".ttml")).write_text('\n'.join(tt + ['</body></tt>']), encoding="utf8")
    # A minor, then F -> C -> G. Change register and instrumentation at each return.
    chords = [(45, 60, 64, 71), (41, 57, 60, 67), (48, 55, 64, 71), (43, 59, 62, 69)]
    tune = [(76, 79, 81, 84), (83, 81, 79, 76), (72, 76, 79, 83), (81, 79, 74, 76)]
    for bar in range(96):
        at = bar * 2
        chorus = next((i+1 for i, start in enumerate([48,104,152]) if start <= at < start+16), 0)
        quiet = at < 12 or 120 <= at < 144 or at >= 176
        idx = bar % 4 if not chorus else ((at - [0,48,104,152][chorus]) // 2) % 4
        root, *upper = chords[idx]
        if at >= 184:
            root, *upper = (48, 55, 64, 72)
        if waltz:
            # Same harmony and phrase boundaries. Leave air before each return.
            if at in (46, 102, 150):
                note(at, upper[-1]+12, .55, .14, "bell")
                continue
            if at >= 190:
                break
            for beat in range(3):
                onset = at + beat * 2 / 3
                gain = .50 if quiet else (1. if chorus else .79)
                if beat == 0:
                    note(onset, root-12, .92, .23*gain, "bass")
                    drum(onset, "k", .26*gain)
                else:
                    for j, key in enumerate(upper):
                        note(onset, key, .42, .078*gain, "wire", (j-1)*.43)
                    drum(onset, "s", .088*gain)
                if not quiet:
                    drum(onset, "h", .026*gain, -.2)
                key = tune[idx][beat] if chorus else upper[(bar//4+beat)%3]+12
                note(onset, key, .67, .117*gain, "bell", .2)
                if chorus:
                    note(onset, key-12, .88, .115, "bow", -.21)
            continue
        if at in (46, 102, 150):
            air(at, 1.76, .05)
            for j in range(6):
                drum(at+j*.25, "s", .03+.017*j)
            continue
        if at >= 190:
            break
        note(at, root-12, 1.98, .14 if quiet else .245, "bass")
        for j, key in enumerate(upper):
            note(at+j*.035, key, 2.23, .077 if quiet else .092, "bow", (j-1)*.58)
        if not quiet:
            for off in ([0,.75,1.,1.75] if chorus == 2 else [0, 1.]):
                drum(at+off, "k", .32)
            for off in [.5, 1.5]:
                drum(at+off, "s", .104, -.12)
            for j in range(8):
                drum(at+j*.25, "o" if j==7 else "h", .025 if j%2 else .014, .34)
            note(at+1.25,root,.43,.117,"bass")
        if chorus:
            for j,key in enumerate(tune[idx]):
                onset=at+j*.5
                note(onset,key,.59,.175,"wire")
                note(onset+.375,key,.43,.055,"bell",.61)
                if chorus==2:
                    note(onset,key-12,.34,.126,"saw",-.32)
                if chorus==3:
                    note(onset,key-12,.86,.17,"bow",-.2)
                    note(onset,key+12,.62,.046,"bell",.4)
        else:
            for j in range(2 if quiet else 6):
                key=upper[(j+bar//4)%3]
                note(at + j*(.75 if quiet else .3125), key+12, 1.3 if quiet else .48,
                     .109, "bell" if quiet or j%2 else "wire", -.38 if j%2 else .38)
    save(name, 192, .141, (149.8, 150.02))


def element_studies():
    """A hard, regular pulse with a repeated hook and a free-time instrumental."""
    global mix
    mix = np.zeros((40 * SR, 2))
    for bar in range(24):
        at = 1.6 * bar
        root = [38, 34, 41, 36][bar % 4]
        if bar in (7, 19):
            air(at, 1.4, .05)
            continue
        for i in range(4):
            t = at + i * .4
            drum(t, "k", .4)
            if i % 2:
                drum(t, "s", .145)
            drum(t + .2, "o" if i == 3 else "h", .029, (-1)**i * .36)
            note(t, root - 12, .31, .31, "bass")
            if bar >= 4:
                key = root + [24, 31, 36, 38][(i + bar) % 4]
                note(t + .15, key, .23, .13, "wire", -.45 if i % 2 else .45)
        if 8 <= bar < 12 or bar >= 20:
            for i, n in enumerate((74, 72, 69, 65)):
                note(at + i * .4, n + (5 if bar % 2 else 0), .36, .118, "saw")
                note(at + i * .4 + .2, n + 12, .17, .06, "wire", -.35)
    note(38.4, 38, 1.5, .3, "bass")
    note(38.4, 74, 1.4, .18)
    save("FaultLine", 40, .12)
    lines = [
        ("Verse", 3.2, "倒数最后一秒"), ("Verse", 6.4, "穿过城市的背面"),
        ("Pre-Chorus", 9.6, "把风声调大"),
        ("Chorus", 12.8, "沿着裂缝"), ("Chorus", 16, "冲出黑夜"),
        ("Verse", 19.2, "玻璃映着闪电"), ("Verse", 22.4, "列车驶过零点"),
        ("Bridge", 25.6, "一瞬间"), ("Chorus", 32, "沿着裂缝"), ("Chorus", 35.2, "冲出黑夜"),
    ]
    doc = ['<tt xmlns="http://www.w3.org/ns/ttml" xml:lang="zh-Hans"><body dur="40s">']
    for part, at, text in lines:
        stamps = [at + .4 * round(i * 6 / (len(text)-1)) for i in range(len(text))] + [at + 3.]
        spans = ''.join(f'<span begin="{stamps[i]:.2f}s" end="{stamps[i+1]:.2f}s">{c}</span>'
                        for i, c in enumerate(text))
        doc.append(f'<div songPart="{part}"><p begin="{at}s" end="{at+3:.2f}s">{spans}</p></div>')
    (OUT / "FaultLine.ttml").write_text('\n'.join(doc + ['</body></tt>']), encoding="utf8")

    chords = [(43, 55, 62, 69), (40, 59, 66, 71), (36, 55, 64, 74),
              (38, 54, 62, 69), (43, 55, 62, 71)]
    for j, (at, chord) in enumerate(zip((0, 6.83, 14.46, 21.65, 29.39), chords)):
        air(at, 9.5, .008)
        for i, key in enumerate(chord):
            note(at + .34 * i, key, 9.42, .143, "bow", (i - 1.5) * .43)
        note(at + 2.14 + .25*j, chord[-1]+12, 3.6, .073, "bell", .37)
    save("Drift", 40, .35)


if __name__ == "__main__":
    if "--elements" in sys.argv[2:]:
        element_studies()
    elif "--waltz" in sys.argv[2:]:
        first_light(waltz=True)
    elif "--full" in sys.argv[2:]:
        first_light()
    else:
        roma()
        sleeve()
        mad()
