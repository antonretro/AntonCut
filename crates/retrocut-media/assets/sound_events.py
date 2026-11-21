"""AntonCut's sound-event listener: how much each moment of a recording
sounds like a big moment (laughing, cheering, shouting, applause, a crowd,
an explosion, a crash), using Google's YAMNet (Apache 2.0) on this PC.

Job as JSON on stdin:
  {"model": .../yamnet.onnx, "labels": .../labels.txt, "ffmpeg": ..., "path": ..., "from": s, "to": s}
One JSON line out:
  {"hop": 0.48, "events": [0..1 per hop], "speech": [...], "music": [...], "top": [[secs, label, score], ...]}
"""
import json, subprocess, sys

import numpy as np
import onnxruntime as ort

SR = 16000
WIN, HOP, NFFT = 400, 160, 512          # 25 ms window, 10 ms hop
MELS, FMIN, FMAX = 64, 125.0, 7500.0
PATCH, PATCH_HOP = 96, 48               # 0.96 s patches every 0.48 s
NO_WINDOW = getattr(subprocess, 'CREATE_NO_WINDOW', 0)

# The moments worth a Short, and how much each counts.
BIG = {
    'Laughter': 1.0, 'Belly laugh': 1.0, 'Giggle': 0.8, 'Chuckle, chortle': 0.7, 'Snicker': 0.6,
    'Baby laughter': 0.8, 'Cheering': 1.0, 'Applause': 0.9, 'Crowd': 0.6, 'Whoop': 0.9,
    'Shout': 0.8, 'Yell': 0.8, 'Screaming': 0.9, 'Children shouting': 0.7,
    'Explosion': 1.0, 'Boom': 0.8, 'Bang': 0.6, 'Smash, crash': 0.8, 'Gunshot, gunfire': 0.6,
    'Fireworks': 0.7, 'Burst, pop': 0.5,
}


def hz_to_mel(f):
    return 1127.0 * np.log1p(np.asarray(f) / 700.0)


def mel_matrix():
    bins = NFFT // 2 + 1
    freqs = np.linspace(0, SR / 2, bins)
    edges = np.linspace(hz_to_mel(FMIN), hz_to_mel(FMAX), MELS + 2)
    m = hz_to_mel(freqs)
    w = np.zeros((bins, MELS), np.float32)
    for k in range(MELS):
        lo, mid, hi = edges[k], edges[k + 1], edges[k + 2]
        w[:, k] = np.maximum(0, np.minimum((m - lo) / (mid - lo), (hi - m) / (hi - mid)))
    w[0, :] = 0
    return w


def log_mel(x):
    if len(x) < WIN:
        return np.zeros((0, MELS), np.float32)
    n = 1 + (len(x) - WIN) // HOP
    idx = np.arange(WIN)[None, :] + HOP * np.arange(n)[:, None]
    win = 0.5 - 0.5 * np.cos(2 * np.pi * np.arange(WIN) / WIN)  # periodic Hann
    spec = np.abs(np.fft.rfft(x[idx] * win, NFFT))
    return np.log(spec @ mel_matrix() + 0.001).astype(np.float32)


def main():
    job = json.load(sys.stdin)
    labels = [l.strip() for l in open(job['labels'], encoding='utf-8')]
    big = np.zeros(len(labels), np.float32)
    for i, l in enumerate(labels):
        big[i] = BIG.get(l, 0.0)
    music = np.array([('music' in l.lower()) for l in labels])
    speech = labels.index('Speech')
    a, b = float(job.get('from', 0)), float(job.get('to', 0))
    cmd = [job.get('ffmpeg', 'ffmpeg'), '-v', 'error', '-ss', str(a)] + (['-t', str(b - a)] if b > a else []) + \
          ['-i', job['path'], '-vn', '-ac', '1', '-ar', str(SR), '-f', 'f32le', '-']
    raw = subprocess.run(cmd, capture_output=True, creationflags=NO_WINDOW).stdout
    x = np.frombuffer(raw, np.float32)
    mel = log_mel(x)
    o = ort.SessionOptions()
    o.intra_op_num_threads = 2
    s = ort.InferenceSession(job['model'], o, providers=['CPUExecutionProvider'])
    name = s.get_inputs()[0].name
    events, sp, mu, top = [], [], [], []
    for k in range(0, max(0, len(mel) - PATCH + 1), PATCH_HOP):
        p = s.run(None, {name: mel[None, None, k:k + PATCH]})[0][0]
        if p.min() < 0 or p.max() > 1:  # some exports give raw logits
            p = 1 / (1 + np.exp(-p))
        e = p * big
        events.append(round(float(e.max()), 4))
        sp.append(round(float(p[speech]), 4))
        mu.append(round(float(p[music].max()), 4))
        j = int(e.argmax())
        if e[j] > float(job.get('min', 0.2)):
            top.append([round(k * HOP / SR, 2), labels[j], round(float(p[j]), 3)])
    sys.stdout.write(json.dumps({'hop': PATCH_HOP * HOP / SR, 'events': events, 'speech': sp, 'music': mu, 'top': top}) + '\n')


if __name__ == '__main__':
    main()
