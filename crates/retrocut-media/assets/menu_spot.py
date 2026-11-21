"""AntonCut's menu spotter: how likely each moment of a video is a menu,
results, title, loading or system screen rather than gameplay.

stdin:  {"model": ".../vision_model_quantized.onnx", "probe": ".../menu_probe.json",
         "ffmpeg": "ffmpeg", "items": [["video.mp4", 12.5], ...]}
stdout: {"odds": [0.03, 0.97, ...]}   (one per item, -1 if the frame couldn't be read)

The CLIP image model (openai clip-vit-base-patch32, ONNX) describes each
frame as 512 numbers; a small linear layer trained on frames from
Anthony's footage library (labelled by eye) turns that into the odds.
Runs on the processor; nothing leaves the PC.
"""
import json, subprocess, sys

import numpy as np
import onnxruntime as ort

MEAN = np.array([0.48145466, 0.4578275, 0.40821073], np.float32)
STD = np.array([0.26862954, 0.26130258, 0.27577711], np.float32)


def frame(ffmpeg, path, t):
    """The frame at t, the whole picture squashed to 224x224 (as trained)."""
    cmd = [ffmpeg, '-v', 'error', '-ss', f'{max(t, 0):.3f}', '-i', path, '-frames:v', '1',
           '-vf', 'scale=224:224:flags=bicubic', '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-']
    out = subprocess.run(cmd, capture_output=True, timeout=60,
                         creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0)).stdout
    if len(out) < 224 * 224 * 3:
        return None
    x = np.frombuffer(out[:224 * 224 * 3], np.uint8).reshape(224, 224, 3).astype(np.float32) / 255.0
    return ((x - MEAN) / STD).transpose(2, 0, 1)


def main():
    job = json.load(sys.stdin)
    probe = json.load(open(job['probe'], encoding='utf-8'))
    w, b = np.array(probe['w'], np.float32), float(probe['b'])
    opts = ort.SessionOptions()
    opts.intra_op_num_threads = 2
    sess = ort.InferenceSession(job['model'], opts, providers=['CPUExecutionProvider'])
    name = sess.get_inputs()[0].name
    odds = []
    for path, t in job['items']:
        x = frame(job.get('ffmpeg', 'ffmpeg'), path, float(t))
        if x is None:
            odds.append(-1.0)
            continue
        e = sess.run(None, {name: x[None]})[0][0]
        e = e / max(float(np.linalg.norm(e)), 1e-6)
        odds.append(round(float(1 / (1 + np.exp(-(e @ w + b)))), 4))
    json.dump({'odds': odds}, sys.stdout)


if __name__ == '__main__':
    main()
