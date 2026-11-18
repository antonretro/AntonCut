"""Precise word times (the WhisperX method, English). Run by AntonCut after
Whisper (see `transcribe.rs`); the model is downloaded once (about 360 MB).

Whisper finds the words; this pins each one to where it is really spoken,
using a wav2vec2 model and forced alignment (torchaudio). Reads JSON on
stdin: {"audio": path, "words": [{"text","start","end"}...]} (seconds) and
writes the same words with refined start/end to stdout as JSON. A word that
can't be aligned (numbers, symbols) keeps Whisper's times.
"""
import json, os, re, subprocess, sys

import numpy as np
import torch
import torchaudio

RATE = 16000
GAP = 0.8          # a pause this long starts a new stretch
MARGIN = 0.35      # audio either side of a stretch, seconds


FFMPEG = sys.argv[1] if len(sys.argv) > 1 else "ffmpeg"


def load(path):
    raw = subprocess.run([FFMPEG, "-v", "error", "-nostdin", "-i", path, "-vn", "-ac", "1", "-ar", str(RATE), "-f", "f32le", "-"],
                         capture_output=True, check=True).stdout
    return torch.from_numpy(np.frombuffer(raw, dtype=np.float32).copy())


def stretches(words):
    out, cur = [], []
    for i, w in enumerate(words):
        prev = words[cur[-1]] if cur else None
        if cur and (w["start"] - prev["end"] > GAP or prev["text"].rstrip().endswith((".", "!", "?")) or w["end"] - words[cur[0]]["start"] > 12.0):
            out.append(cur); cur = []
        cur.append(i)
    if cur:
        out.append(cur)
    return out


def main():
    job = json.load(sys.stdin)
    words = job["words"]
    dev = "cuda" if torch.cuda.is_available() else "cpu"
    bundle = torchaudio.pipelines.WAV2VEC2_ASR_BASE_960H
    model = bundle.get_model().to(dev).eval()
    labels = bundle.get_labels()
    index = {c: i for i, c in enumerate(labels)}
    audio = load(job["audio"])
    total = len(audio) / RATE
    out = [dict(w) for w in words]
    for group in stretches(words):
        a = max(0.0, words[group[0]]["start"] - MARGIN)
        b = min(total, words[group[-1]]["end"] + MARGIN)
        clip = audio[int(a * RATE):int(b * RATE)]
        if len(clip) < RATE // 10:
            continue
        # Letters each word is spelled with; words with none are skipped.
        spelled = []
        for i in group:
            letters = [c for c in re.sub(r"[^A-Z']", "", words[i]["text"].upper()) if c in index]
            if letters:
                spelled.append((i, letters))
        if not spelled:
            continue
        tokens, owner = [], []
        for k, (i, letters) in enumerate(spelled):
            if k:
                tokens.append(index["|"]); owner.append(None)
            for c in letters:
                tokens.append(index[c]); owner.append(i)
        with torch.inference_mode():
            emission, _ = model(clip.unsqueeze(0).to(dev))
            emission = torch.log_softmax(emission, dim=-1)
        frames = emission.shape[1]
        if frames < len(tokens):
            continue
        try:
            aligned, scores = torchaudio.functional.forced_align(emission, torch.tensor([tokens], dtype=torch.int32, device=dev), blank=0)
        except Exception:
            continue
        spans = torchaudio.functional.merge_tokens(aligned[0], scores[0].exp())
        secs = (len(clip) / RATE) / frames
        # merge_tokens gives one span per token, in order.
        first, last = {}, {}
        for tok, span in zip(range(len(tokens)), spans):
            i = owner[tok]
            if i is None:
                continue
            first.setdefault(i, span.start)
            last[i] = span.end
        for i in first:
            s, e = a + first[i] * secs, a + last[i] * secs
            ws, we = words[i]["start"], words[i]["end"]
            # Trust the aligner only near where Whisper heard the word: when
            # Whisper's text doesn't match the speech (retakes, mumbles) the
            # alignment can drift seconds away, and a rough time beats a wrong one.
            if ws - 0.6 <= s <= we + 0.3 and ws - 0.3 <= e <= we + 0.6 and e > s:
                out[i]["start"], out[i]["end"] = round(s, 3), round(e, 3)
                out[i]["aligned"] = True
    json.dump({"words": out, "device": dev}, sys.stdout)


if __name__ == "__main__":
    main()
