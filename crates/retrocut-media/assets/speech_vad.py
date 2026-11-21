"""AntonCut's speech finder: how sure Silero VAD (MIT) is that someone is
talking, every 32 ms of a recording, on this PC.

Job as JSON on stdin: {"model": .../silero_vad.onnx, "ffmpeg": ..., "path": ...}
One JSON line out: {"hop": 0.032, "speech": [0..1, ...]}
The sound is cut into 30 s pieces that are run side by side (each keeps its
own memory), so an hour takes seconds.
"""
import json, subprocess, sys

import numpy as np
import onnxruntime as ort

SR, FRAME, PIECE = 16000, 512, 30 * 16000 // 512
NO_WINDOW = getattr(subprocess, 'CREATE_NO_WINDOW', 0)


def main():
    job = json.load(sys.stdin)
    cmd = [job.get('ffmpeg', 'ffmpeg'), '-v', 'error', '-i', job['path'], '-vn', '-ac', '1', '-ar', str(SR), '-f', 'f32le', '-']
    x = np.frombuffer(subprocess.run(cmd, capture_output=True, creationflags=NO_WINDOW).stdout, np.float32)
    n = len(x) // FRAME
    if n == 0:
        sys.stdout.write(json.dumps({'hop': FRAME / SR, 'speech': []}) + '\n')
        return
    frames = x[: n * FRAME].reshape(n, FRAME)
    pieces = -(-n // PIECE)
    grid = np.zeros((pieces * PIECE, FRAME), np.float32)
    grid[:n] = frames
    grid = grid.reshape(pieces, PIECE, FRAME)
    o = ort.SessionOptions()
    o.intra_op_num_threads = 2
    s = ort.InferenceSession(job['model'], o, providers=['CPUExecutionProvider'])
    state = np.zeros((2, pieces, 128), np.float32)
    sr = np.array(SR, np.int64)
    out = np.zeros((pieces, PIECE), np.float32)
    # Silero wants the last 64 samples of the frame before in front of each frame.
    ctx = np.zeros((pieces, 64), np.float32)
    for k in range(PIECE):
        f = grid[:, k]
        p, state = s.run(None, {'input': np.concatenate([ctx, f], axis=1), 'state': state, 'sr': sr})
        ctx = f[:, -64:]
        out[:, k] = p[:, 0]
    speech = out.reshape(-1)[:n]
    sys.stdout.write(json.dumps({'hop': FRAME / SR, 'speech': [round(float(v), 2) for v in speech]}) + '\n')


if __name__ == '__main__':
    main()
