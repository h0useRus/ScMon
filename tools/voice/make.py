"""Makes the voice lines (crates/sc-voice/assets/<voice>/<human|alien>/<line>.wav).

Speech: Kokoro-82M (Apache 2.0, https://huggingface.co/hexgrad/Kokoro-82M) through kokoro-onnx, all on
this computer; then our own treatment. See README.md here.

    python make.py --model kokoro-v1.0.onnx --voices voices-v1.0.bin --out ../../crates/sc-voice/assets
"""

import argparse
import pathlib
import wave

import numpy as np
from scipy import signal

RATE = 24000

# Phonemes, not text: from the text the first syllable gets lost ("too low to rain").
TERRAIN = "/tˌɛɹˈeɪn!"

# line id -> (text, speed, tones before it). The ids are the files' names (messages.rs `id`).
# A list: said one by one with pauses (seconds) between; a text with `|` is said as one and cut
# there; one that ends with `^` gets its last "p" hard (`hard_p`); one that starts with `/` is
# phonemes. The text or the speed by voice where one does not suit both: slow, the female PULL UP sounds soft, not like a warning.
LINES = {
    "too_low_terrain": (["Too low.", 0.22, TERRAIN], 0.92, None),
    "terrain": ([TERRAIN, 0.18, TERRAIN], 0.92, None),
    # As an airliner's: two rising sweeps and the words, over in the 2 s that the FAA gives one
    # cycle (TSO-C151b, appendix 1, 3.3 e: "Whoop-Whoop").
    # The male voice runs the words together after "Pull!": a dash makes it part them itself.
    "pull_up": (
        {"female": ["Pull!| Up!", 0.1], "male": ["Pull —| up!^", 0.08]},
        {"female": 1.1, "male": 1.0},
        "warning",
    ),
    "hull_low": ("Caution. Hull integrity low.", 1.0, "caution"),
    "hull_critical": ("Warning. Hull integrity critical.", 1.05, "warning"),
    "shields_low": ("Caution. Shields low.", 1.0, "caution"),
    "shields_critical": ("Warning. Shields critical.", 1.05, "warning"),
    "missile": ("Missile detected!", 1.0, "warning"),
    "proximity": ("Proximity alert!", 1.0, "warning"),
    "hit": ("Taking hits!", 1.0, "warning"),
    "power": ("Power plant fault.", 1.0, "caution"),
    "thrusters": ("Caution. Thruster fault.", 1.0, "caution"),
    "shield_generator": ("Shield generator fault.", 0.85, "caution"),
    "weapons": ("Weapons fault.", 1.0, "caution"),
    "cooling": ("Cooling fault.", 0.85, "caution"),
    "radar": ("Radar fault.", {"female": 0.85, "male": 1.0}, "caution"),
    "quantum_drive": ("Quantum drive fault.", 1.0, "caution"),
    "fuel_low": ("Caution. Fuel low.", 1.0, "caution"),
    "fuel_critical": ("Warning. Fuel critical.", 1.05, "warning"),
    "boost_low": ("Boost low.", 1.0, "caution"),
    "quantum_interrupted": ("Warning. Quantum travel interrupted.", 1.05, "warning"),
    "quantum_arrived": ("Quantum travel complete.", 1.0, "notice"),
    "contract": ("New contract.", 1.0, "notice"),
    "objective": ("New objective.", 1.0, "notice"),
    "health_low": ("Health low.", 1.0, None),
    "health_critical": ("Health critical.", 1.05, None),
    "hydration_low": ("Hydration low.", 1.0, None),
    "hydration_critical": ("Hydration critical.", 1.05, None),
    "nutrition_low": ("Nutrition low.", 1.0, None),
    "nutrition_critical": ("Nutrition critical.", 1.05, None),
    "radiation": ("Radiation detected.", 1.0, None),
    "air_bad": ("Air bad.", 0.85, None),
    "air_ok": ("Air okay.", 0.85, None),
}

# Said on foot, where no ship speaks: only in the human voice, and without tones.
HUMAN = {
    "health_low", "health_critical", "hydration_low", "hydration_critical", "nutrition_low",
    "nutrition_critical", "radiation", "air_bad", "air_ok",
}  # fmt: skip

# The app's voices: Kokoro voice, pitch of the synthetic tone in Hz.
VOICES = {"female": ("af_bella", 196.0), "male": ("am_michael", 98.0)}
# The treatment by whose ship it is (makers.rs `alien`): a ship's computer, or half synthetic.
STYLES = ("human", "alien")


def band(x, lo, hi, order=2):
    return signal.sosfilt(signal.butter(order, [lo, hi], "bandpass", fs=RATE, output="sos"), x)


def rms(x):
    return float(np.sqrt(np.mean(x**2)) + 1e-9)


def trim(x):
    loud = np.flatnonzero(np.abs(x) > 0.012 * np.abs(x).max())
    a, b = max(loud[0] - 240, 0), min(loud[-1] + 1200, len(x))
    x = x[a:b].copy()
    n = 240
    x[:n] *= np.linspace(0, 1, n)
    x[-n:] *= np.linspace(1, 0, n)
    return x


def cut(x):
    """Two words said as one phrase, apart: at the quietest point between them."""
    x = trim(x)
    env = np.sqrt(np.convolve(x**2, np.ones(360) / 360, "same"))
    # Not later: the stop before the last "p" of "up" is as quiet.
    a, b = int(0.25 * len(x)), int(0.6 * len(x))
    at = a + int(np.argmin(env[a:b]))
    assert env[at] < 0.15 * rms(x), "no pause between the words: say it another way"
    return trim(x[:at]), trim(x[at:])


def hard_p(x):
    """The last "p" short and hard: a long breath after it is heard as a soft one."""
    env = np.sqrt(np.convolve(x**2, np.ones(120) / 120, "same")) / rms(x)
    lo = int(0.3 * len(x))
    shut = lo + int(np.argmin(env[lo : int(0.85 * len(x))]))
    end, burst = shut, shut
    while env[end] < 0.12:
        end -= 1
    while burst < len(x) - 1 and env[burst] < 0.06:
        burst += 1
    vowel = x[:end].copy()
    n = int(0.008 * RATE)
    vowel[-n:] *= np.linspace(1, 0, n)
    p = x[burst : burst + int(0.03 * RATE)]
    p = signal.sosfilt(signal.butter(3, 2500, fs=RATE, output="sos"), p)
    p = p * 1.3 * np.linspace(1, 0, len(p)) ** 0.7
    return np.concatenate([vowel, np.zeros(int(0.055 * RATE)), p, np.zeros(int(0.01 * RATE))])


def speak(tts, voice, text, speed):
    """The bare speech of a line's text (see LINES)."""

    def say(t):
        raw, rate = tts.create(
            t.lstrip("/").rstrip("^").replace("|", ""), voice=voice, speed=speed, lang="en-us", is_phonemes=t[0] == "/"
        )
        assert rate == RATE
        return np.asarray(raw, float)

    if isinstance(text, str):
        return say(text)
    even = lambda x: x / rms(x) * 0.1
    out = []
    for i, part in enumerate(text):
        if not isinstance(part, str):
            continue
        # The pause after this part (for a cut one, inside it).
        pause = text[i + 1] if i + 1 < len(text) else 0.0
        gap = np.zeros(int(pause * RATE))
        if "|" in part:
            a, b = cut(say(part))
            if part.endswith("^"):
                b = hard_p(b)
            out += [even(a), gap, even(b)]
        else:
            out += [even(trim(say(part))), gap]
    return np.concatenate(out)


def compress(x, ratio=3.0, threshold=0.12):
    """Even loudness: a machine does not trail off."""
    sos = signal.butter(1, 18, fs=RATE, output="sos")
    env = np.sqrt(np.maximum(signal.sosfiltfilt(sos, x**2), 1e-8))
    gain = np.where(env > threshold, (threshold / env) ** (1 - 1 / ratio), 1.0)
    return x * gain


def chorus(x, ms, depth_ms, hz, phase):
    """A copy with a slowly moving delay: the second, slightly detuned voice."""
    t = np.arange(len(x))
    delay = (ms + depth_ms * np.sin(2 * np.pi * hz * t / RATE + phase)) * RATE / 1000
    return np.interp(t - delay, t, x, left=0.0)


def vocoder(x, pitch):
    """The words on a steady synthetic tone."""
    t = np.arange(len(x)) / RATE
    tone = sum(signal.sawtooth(2 * np.pi * pitch * k * t) for k in (1.0, 1.004, 1.5))
    noise = np.random.default_rng(7).normal(size=len(x))
    edges = np.geomspace(120, 9000, 25)
    smooth = signal.butter(2, 35, fs=RATE, output="sos")
    out = np.zeros(len(x))
    for lo, hi in zip(edges[:-1], edges[1:]):
        env = np.maximum(signal.sosfiltfilt(smooth, np.abs(band(x, lo, hi))), 0)
        carrier = band(tone if hi < 4000 else noise, lo, hi)
        out += env * carrier / rms(carrier)
    return out * rms(x) / rms(out)


def room(x, wet, tail_s=0.32):
    """A small metal room: dense short reflections."""
    n = int(tail_s * RATE)
    rng = np.random.default_rng(3)
    ir = rng.normal(size=n) * np.exp(-6.9 * np.arange(n) / n)
    ir = band(ir, 500, 6500)
    ir = np.concatenate([np.zeros(int(0.012 * RATE)), ir / np.sqrt(np.sum(ir**2))])
    dry = np.concatenate([x, np.zeros(len(ir) - 1)])
    return dry + wet * signal.fftconvolve(x, ir)


def treat(x, style, pitch):
    x = compress(trim(x))
    if style == "alien":
        # The consonants stay the speaker's own, or the words get lost.
        air = signal.sosfilt(signal.butter(2, 2500, "highpass", fs=RATE, output="sos"), x)
        x = 0.6 * x + 0.65 * vocoder(x, pitch) + 0.5 * air
        x += 0.2 * x * np.sin(2 * np.pi * 55 * np.arange(len(x)) / RATE)
    double = chorus(x, 11, 0.8, 0.7, 0.0) + chorus(x, 17, 1.0, 0.5, 2.0)
    x = x + 0.32 * double
    # A faint metallic ring (a 6 ms comb).
    d = int(0.006 * RATE)
    a = np.zeros(d + 1)
    a[0], a[d] = 1.0, -0.28
    x = signal.lfilter([1.0], a, x)
    # The speaker: no rumble, clear consonants.
    x = signal.sosfilt(signal.butter(2, 170, "highpass", fs=RATE, output="sos"), x)
    x = x + 0.5 * band(x, 2200, 5200, 1)
    return room(x, 0.2)


def tones(kind):
    """Two rising sweeps for a warning, two soft tones for a caution, one for a notice."""
    if kind == "warning":
        return sweeps()
    notes = {
        "caution": [(740, 0.11), (988, 0.17)],
        "notice": [(1319, 0.2)],
    }[kind]
    out = []
    for hz, secs in notes:
        t = np.arange(int(secs * RATE)) / RATE
        y = np.sin(2 * np.pi * hz * t) + 0.3 * np.sin(4 * np.pi * hz * t)
        y *= np.minimum(1, np.minimum(t / 0.006, (secs - t) / 0.03))
        out += [y, np.zeros(int(0.035 * RATE))]
    return room(np.concatenate(out), 0.25, 0.2)


def sweeps(lo=400, hi=2000, secs=0.34, gap=0.08):
    """Two rising sweeps with a few overtones."""
    t = np.arange(int(secs * RATE)) / RATE
    # Evenly in pitch: the phase of an exponential sweep.
    k = np.log(hi / lo) / secs
    phase = 2 * np.pi * lo * (np.exp(k * t) - 1) / k
    y = sum(np.sin(n * phase) / n**1.2 for n in (1, 2, 3, 4))
    y *= np.minimum(1, np.minimum(t / 0.02, (secs - t) / 0.03))
    return room(np.concatenate([y, np.zeros(int(gap * RATE)), y]), 0.15, 0.15)


def finish(x, kind):
    x = x / rms(x) * 0.16
    if kind:
        y = tones(kind)
        y = y / rms(y) * (0.1 if kind == "warning" else 0.09)
        # The words start in the tail of the tones.
        at = len(y) - int(0.12 * RATE)
        out = np.zeros(at + len(x))
        out[: len(y)] += y
        out[at:] += x
        x = out
    x = np.tanh(x * 1.25)
    x = x / np.abs(x).max() * 0.89
    loud = np.flatnonzero(np.abs(x) > 0.002)
    x = x[: loud[-1] + 1].copy()
    x[-480:] *= np.linspace(1, 0, 480)
    return (x * 32767).astype("<i2")


def save(to, pcm):
    to.parent.mkdir(parents=True, exist_ok=True)
    with wave.open(str(to), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(pcm.tobytes())
    print(f"{to.parent.parent.name}/{to.parent.name}/{to.stem}: {len(pcm) / RATE:.2f} s")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--model", required=True)
    ap.add_argument("--voices", required=True)
    ap.add_argument("--out", required=True, type=pathlib.Path)
    ap.add_argument("--only", nargs="*", choices=LINES, help="these lines, not all")
    o = ap.parse_args()
    from kokoro_onnx import Kokoro

    # A message without a clip gets the tones of its style alone.
    for kind in ("warning", "caution", "notice"):
        save(o.out / "tones" / f"{kind}.wav", finish(tones(kind), None))
    tts = Kokoro(o.model, o.voices)
    for name, (voice, pitch) in VOICES.items():
        for line, (text, speed, kind) in LINES.items():
            if o.only and line not in o.only:
                continue
            text, speed = (x[name] if isinstance(x, dict) else x for x in (text, speed))
            raw = speak(tts, voice, text, speed)
            for style in STYLES[:1] if line in HUMAN else STYLES:
                save(o.out / name / style / f"{line}.wav", finish(treat(raw, style, pitch), kind))


if __name__ == "__main__":
    main()
