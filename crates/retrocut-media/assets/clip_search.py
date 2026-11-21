"""AntonCut's footage search: find moments in videos by describing them.

Two jobs, as JSON on stdin; one JSON line out per progress step and a final
{"done": ...} line:

  {"job": "index", "model_dir": ..., "ffmpeg": ..., "cache": ..., "files": [path, ...], "step": 3}
      For each video, one frame about every `step` seconds (keyframes only,
      so it is quick even on a slow drive) is described by the CLIP image
      model; the 512 numbers per frame are saved in `cache` (one .npz per
      file, named by its path, size and date), so it is done once.
  {"job": "search", "model_dir": ..., "cache": ..., "files": [...], "query": "coaster loop", "limit": 24}
      The query is described by the CLIP text model, and the frames whose
      description is closest come back: [[path, seconds, score], ...], at
      most one per 6 s of each video.

Everything runs on this PC.
"""
import hashlib, json, os, subprocess, sys

import numpy as np
import onnxruntime as ort

MEAN = np.array([0.48145466, 0.4578275, 0.40821073], np.float32)
STD = np.array([0.26862954, 0.26130258, 0.27577711], np.float32)
NO_WINDOW = getattr(subprocess, 'CREATE_NO_WINDOW', 0)


def say(obj):
    sys.stdout.write(json.dumps(obj) + '\n')
    sys.stdout.flush()


def key(path):
    st = os.stat(path)
    return hashlib.sha1(f'{os.path.abspath(path)}|{st.st_size}|{int(st.st_mtime)}'.encode()).hexdigest()[:20]


def session(path):
    o = ort.SessionOptions()
    o.intra_op_num_threads = 4
    return ort.InferenceSession(path, o, providers=['CPUExecutionProvider'])


def frames(ffmpeg, path, step):
    """(seconds, 224x224 RGB) for keyframes about `step` s apart."""
    # showinfo reports each frame's time at the info level.
    cmd = [ffmpeg, '-v', 'info', '-nostats', '-hide_banner', '-skip_frame', 'nokey', '-i', path, '-vf',
           f"select='isnan(prev_selected_t)+gte(t-prev_selected_t\\,{step})',scale=224:224:flags=bilinear,showinfo",
           '-fps_mode', 'vfr', '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-']
    p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, creationflags=NO_WINDOW)
    raw, err = p.communicate()
    times = []
    for line in err.decode('utf-8', 'replace').splitlines():
        if 'pts_time:' in line:
            try:
                times.append(float(line.split('pts_time:')[1].split()[0]))
            except ValueError:
                pass
    n = len(raw) // (224 * 224 * 3)
    imgs = np.frombuffer(raw[: n * 224 * 224 * 3], np.uint8).reshape(n, 224, 224, 3)
    return times[:n], imgs


def index(job):
    vis = session(os.path.join(job['model_dir'], 'vision_model_quantized.onnx'))
    name = vis.get_inputs()[0].name
    os.makedirs(job['cache'], exist_ok=True)
    files = job['files']
    for i, f in enumerate(files):
        try:
            out = os.path.join(job['cache'], key(f) + '.npz')
        except OSError:
            continue
        if os.path.exists(out):
            say({'progress': (i + 1) / len(files), 'file': f, 'cached': True})
            continue
        times, imgs = frames(job.get('ffmpeg', 'ffmpeg'), f, float(job.get('step', 3)))
        embs = []
        for k in range(0, len(imgs), 16):
            x = ((imgs[k:k + 16].astype(np.float32) / 255.0 - MEAN) / STD).transpose(0, 3, 1, 2)
            e = vis.run(None, {name: x})[0]
            embs.append(e / np.linalg.norm(e, axis=1, keepdims=True))
        e = np.concatenate(embs) if embs else np.zeros((0, 512), np.float32)
        np.savez_compressed(out, t=np.array(times, np.float32), e=e.astype(np.float16), path=f)
        say({'progress': (i + 1) / len(files), 'file': f, 'frames': len(times)})
    say({'done': True})


def search(job):
    from tokenizers import Tokenizer
    tok = Tokenizer.from_file(os.path.join(job['model_dir'], 'tokenizer.json'))
    ids = tok.encode(job['query']).ids[:77]
    txt = session(os.path.join(job['model_dir'], 'text_model_quantized.onnx'))
    q = txt.run(None, {txt.get_inputs()[0].name: np.array([ids], np.int64)})[0][0]
    q = q / np.linalg.norm(q)
    found = []
    for f in job['files']:
        try:
            p = os.path.join(job['cache'], key(f) + '.npz')
        except OSError:
            continue
        if not os.path.exists(p):
            continue
        d = np.load(p)
        if len(d['t']) == 0:
            continue
        s = d['e'].astype(np.float32) @ q
        for k in np.argsort(-s):
            found.append((float(s[k]), f, float(d['t'][k])))
    found.sort(key=lambda x: -x[0])
    out, limit = [], int(job.get('limit', 24))
    for score, f, t in found:
        if any(o[0] == f and abs(o[1] - t) < 6 for o in out):
            continue
        out.append([f, round(t, 2), round(score, 4)])
        if len(out) >= limit:
            break
    say({'done': True, 'results': out})


if __name__ == '__main__':
    job = json.load(sys.stdin)
    {'index': index, 'search': search}[job['job']](job)
