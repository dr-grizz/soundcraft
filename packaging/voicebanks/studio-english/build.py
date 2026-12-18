"""Prepare the optional Studio English recording bank offline. See README.md."""

import csv
import hashlib
import math
import shutil
from collections import Counter, defaultdict
from dataclasses import dataclass
from functools import lru_cache
from itertools import combinations
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory

import numpy as np
import pyarrow.parquet as pq
from scipy.io import wavfile
from scipy.signal import resample_poly

out = Path("Studio English")
V = "aa ae ah ao aw ay eh er ey ih iy ow oy uh uw".split()
C = "b ch d dh f g hh jh k l m n ng p r s sh t th v w y z zh".split()
S = 44100
P = {"A2": 45, "Cis3": 49, "E3": 52, "Fis3": 54, "A3": 57, "Cis4": 61, "E4": 64, "Fis4": 66, "A4": 69}


def db(x):
    return float(10 * np.log10(np.mean(x * x) + 1e-10))


def metrics(y, hz):
    # Normalized cross-correlation near the recorded key. Use multiple frames
    # across the sustain and prefer stable, nearly periodic vowels.
    fsize = int(0.070 * S) // 4 * 4
    ctrs = (np.array([0.28, 0.50, 0.72]) * len(y)).astype(int).clip(fsize // 2, len(y) - fsize // 2)
    t = np.arange(-fsize // 2, fsize // 2)
    w = y[ctrs[:, None] + t]
    energy = 10 * np.log10(np.mean(w * w, axis=1) + 1e-10)
    z = w.reshape(3, -1, 4).mean(axis=2)
    z -= z.mean(axis=1, keepdims=True)
    n = z.shape[1]
    ac = np.fft.irfft(abs(np.fft.rfft(z, 2048)) ** 2, 2048)[:, :n]
    sums = np.cumsum(np.pad(z * z, ((0, 0), (1, 0))), axis=1)
    corr = 2 * ac / (sums[:, n:] - sums[:, :n] + sums[:, :0:-1] + 1e-14)
    lo, hi = round(S / 4 / hz * 0.77), round(S / 4 / hz * 1.30)
    ix = lo + np.argmax(corr[:, lo:hi], axis=1)
    a, b, c = corr[np.arange(3)[:, None], ix[:, None] + [-1, 0, 1]].T
    period = ix + 0.5 * (a - c) / np.minimum(a + c - 2 * b, -1e-10)
    midi = 69 + 12 * np.log2(S / 4 / period / 440)
    tilt = db(np.diff(w, axis=1)) - db(w)
    return [
        round(float(i), 4)
        for i in (np.median(energy), np.median(midi), np.min(b), np.ptp(midi), np.ptp(energy), tilt)
    ]


def verify(src, expected):
    with src.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != expected:
            raise ValueError(f"Unexpected SHA-256 for {src}, check the dataset revision")


def read_pcm(path):
    sr, pcm = wavfile.read(path)
    if sr != S or pcm.ndim != 1 or pcm.dtype != np.int16:
        raise ValueError("Expected mono 44.1 kHz PCM16")
    return pcm.astype(np.float64) / 32768


def extract(folder):
    src = Path("corpus.parquet")
    verify(src, "aa120ae69efc657d92a63564d811911d75eb496e5dbf5facf1e153895a2875f6")
    verify(Path("LICENSE"), "d710df9f34a6b515890efc87eef2a4b8b83ad891103d819feb5c22361179b089")
    index = []
    for batch in pq.ParquetFile(src).iter_batches(50):
        for r in batch.to_pylist():
            if r["language"] != "en":
                continue
            if r["split"] != "train" or r["synthetic"] or r["licence"] != "CC-BY-4.0":
                raise ValueError("Expected organic CC BY 4.0 training data")
            a = r.pop("audio")["bytes"]
            pitch = P[r["pitch_folder"].split("_")[-1]]
            f = folder / f"{len(index)}.wav"
            f.write_bytes(a)
            x = read_pcm(f)
            ph = r["ph_seq"].split()
            bounds = np.rint(np.r_[0, np.cumsum(list(map(float, r["ph_dur"].split())))] * S).astype(int)
            bounds = np.clip(bounds, 0, len(x))
            if len(bounds) != len(ph) + 1:
                raise ValueError("Mismatched phoneme boundaries")
            vals = {}
            for i, p in enumerate(ph):
                if p in V and bounds[i + 1] - bounds[i] > 0.122 * S:
                    vals[i] = metrics(x[bounds[i] : bounds[i + 1]], 440 * 2 ** ((pitch - 69) / 12))
            index.append(dict(n=len(index), take=r["take"], pitch=pitch, ph=ph, b=bounds.tolist(), v=vals))
    return index


velocities = [56, 88, 112]
layers = ["Soft", "Medium", "Strong"]


def frames(ms):
    return int(round(ms * 0.001 * S))


@dataclass
class Choice:
    n: int
    i: int
    quality: float
    level: float
    brightness: float
    pitch: float
    strength: float


def collect(data):
    bodies = defaultdict(list)
    tails = defaultdict(list)
    for row in data:
        root = row["pitch"]
        ph, b = row["ph"], row["b"]
        for i, m in row["v"].items():
            e, f, p, drift, amp, brightness = m
            length = (b[i + 1] - b[i]) / S
            if abs(f - root) > 0.83 or p < 0.68 or drift > 1.3 or amp > 8.5 or length < 0.171 or e < -48:
                continue
            v = ph[i]
            # Penalize unstable pitch, volume swings and context bleed.
            quality = (
                3.5 * (p - 1)
                - 0.43 * drift
                - 0.06 * amp
                - 0.48 * abs(f - root)
                + 0.35 * min(length / 0.42, 1)
            )
            strength = e + 0.50 * brightness

            def make(index, merit):
                return Choice(row["n"], index, merit, e, brightness, f, strength)

            bodies[root, v].append(
                make(i, quality + 0.45 * (ph[i - 1] in V + ["SP"]) + 0.2 * (ph[i + 1] in V))
            )
            if ph[i - 1] in C and b[i] - b[i - 1] > frames(16):
                onset = ph[i - 1]
                cl = (b[i] - b[i - 1]) / S
                extra = 0.35 * (ph[i - 2] in V + ["SP"]) - 0.7 * abs(cl - 0.09)
                bodies[root, onset + " " + v].append(make(i, quality + extra))
            if ph[i + 1] in C and b[i + 2] - b[i + 1] > frames(22):
                end = ph[i + 1]
                cl = (b[i + 2] - b[i + 1]) / S
                merit = (
                    quality
                    - 0.85 * abs(cl - 0.074) / 0.09
                    + 0.22 * (ph[i + 2] in V + ["SP"] if i + 2 < len(ph) else False)
                )
                tails[root, v + " " + end].append(make(i + 1, merit))
                tails[root, end].append(make(i + 1, merit))
    return bodies, tails


def pick_three(items):
    # For one alias at one original pitch, select three different performances.
    # Use level plus spectral tilt to rank relative vocal effort. Seek stability
    # within each register, then a useful contrast at either side of the center.
    choices = sorted(items, key=lambda a: a.strength)
    if len(choices) < 3:
        return []
    center = median(c.strength for c in choices)
    target = [center - 2.2, center, center + 2.2]
    if len(choices) > 14:
        shortlist = sorted(
            set(
                j
                for t in target
                for j in sorted(
                    range(len(choices)),
                    key=lambda j: 0.20 * abs(choices[j].strength - t) - choices[j].quality,
                )[:5]
            )
        )
        choices = [choices[i] for i in shortlist]

    def score(trio):
        gap = min(trio[1].strength - trio[0].strength, trio[2].strength - trio[1].strength)
        return sum(c.quality - 0.2 * abs(c.strength - t) for t, c in zip(target, trio)) + 0.35 * min(gap, 1.6)

    return max(combinations(choices, 3), key=score)


def selections(data):
    bodies, tails = collect(data)
    for (root, key), choices in bodies.items():
        for layer, item in enumerate(pick_three(choices)):
            yield (root, layer, key, "vowel", item)
    # Consonants and releases stay short at their original playback speed.
    for (root, key), choices in tails.items():
        yield (root, 1, key, "release", max(choices, key=lambda c: c.quality))


def cut(key, kind, c, layer, data, read):
    row = data[c.n]
    b, i = row["b"], c.i
    if kind == "vowel":
        cv = " " in key
        lead = min(b[i] - b[i - 1] + frames(3), frames(142)) if cv else 0
        start = b[i] - lead if cv else b[i] + frames(30)
        last = key.split()[-1]
        margin = 22 if last in ["ay", "ow", "ey", "aw", "oy"] else 44
        end = min(b[i + 1] - frames(margin), b[i] + frames(590))
        fixed = lead + frames(18) if cv else 0
        target = [-20.4, -19.75, -19.1][layer]
        overlap = min(frames(38), round(lead * 0.38))
    else:
        fixed = lead = overlap = 0
        start = b[i] - frames(19 if " " in key else 3)
        last = key.split()[-1]
        # Keep the burst after the closure of a stop, even when a singer
        # holds the closure longer than the available release time.
        if last in ["p", "b", "t", "d", "k", "g", "ch", "jh"]:
            start = max(start, b[i + 1] - frames(84))
        end = min(b[i + 1], start + frames(80))
        target = -22.5 if last in ["n", "m", "ng", "l", "w", "r", "y"] else -26
    segment = read(c.n)[start:end].copy()
    segment -= np.mean(segment)
    level = db(segment[fixed:]) if kind == "vowel" else db(segment)
    gain = min(20, target - level, 20 * math.log10(0.59 / max(0.00001, np.max(abs(segment)))))
    if kind == "release":
        gain = min(gain, -16.5 - c.level)
    segment *= 10 ** (gain / 20)
    ramp = min(len(segment) // 4, frames(3))
    segment[:ramp] *= np.linspace(0, 1, ramp)
    segment[-ramp:] *= np.linspace(1, 0, ramp)
    x = resample_poly(segment, 160, 147)
    return x, start, end, lead, fixed, overlap, gain


def build(source_dir):
    if out.exists():
        raise FileExistsError(f"Choose a clean working directory. {out} already exists.")

    @lru_cache(maxsize=256)
    def read(n):
        return read_pcm(source_dir / f"{n}.wav")

    data = extract(source_dir)
    choices = sorted(selections(data), key=lambda a: (a[0], a[1], a[2]))
    if len(choices) != 12328 or set(C + V).difference(item[2] for item in choices):
        raise ValueError("Incomplete sample inventory")
    out.mkdir()
    shutil.copyfile(Path(__file__).with_name("Credits.txt"), out / "Credits.txt")
    shutil.copyfile("LICENSE", out / "LICENSE")
    with (
        (out / "oto.ini").open("w", encoding="utf-8", newline="") as oto,
        (out / "Sources.tsv").open("w", encoding="utf-8", newline="") as log,
    ):
        oto.write("# Studio English | sung English | credit wik_wav (CC BY 4.0) | see Credits.txt\n")
        writer = csv.writer(log, delimiter="\t", lineterminator="\n")
        writer.writerow(
            "sample alias kind root velocity source_take start_44100 end_44100 source_midi source_dbfs source_spectral_tilt_db gain_db".split()
        )
        last = None
        for root, layer, key, kind, c in choices:
            if (root, layer) != last:
                last = (root, layer)
                print(root, layers[layer], flush=True)
                oto.write(f"#soundcraft-layer={root},{velocities[layer]}\n")
                folder = Path(str(root)) / layers[layer]
                (out / folder).mkdir(exist_ok=True, parents=True)
            x, start, end, lead, fixed, overlap, gain = cut(key, kind, c, layer, data, read)
            name = folder / ("unit_" + key.replace(" ", "_") + ".wav")
            wavfile.write(out / name, 48000, np.floor(np.clip(x * 32768, -32768, 32767)).astype(np.int16))
            oto.write(
                f"{name}={key},0,{fixed * 1000 / S:.3f},0,{lead * 1000 / S:.3f},{overlap * 1000 / S:.3f}\n"
            )
            writer.writerow(
                [
                    name,
                    key,
                    kind,
                    root,
                    velocities[layer],
                    data[c.n]["take"],
                    start,
                    end,
                    c.pitch,
                    c.level,
                    c.brightness,
                    round(gain, 3),
                ]
            )
    print(len(choices), Counter(k for *_, k, c in choices))


if __name__ == "__main__":
    with TemporaryDirectory() as work:
        build(Path(work))
