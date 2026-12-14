"""Bake the random fields of Shimmer's approved look-dev scripts (made when the scene was called Gust) for the study's still mode.

The look-dev scripts (artifacts/scenes/gust-study/approved/gust_r{2,3,4}.py, later-rounds/streak_r9.py) draw their
gust field, length noise, cell break-up, speck lottery and grain from numpy generators. The real-time scene makes its
own fields on the GPU; the still mode loads these instead, so a still can be put beside the approved PNG pixel for pixel.

  python -I bake_fields.py <src.png> <out-dir>
writes <out-dir>/<W>x<H>/a.f32 (RGBA float32, rows top first): gust (amount 1), smooth_noise(40, 7), cells at 9 px
(seed 11), cells at 13 px (seed 11); and b.f32: speck lottery (seed 5, < 0.5), grain (seed 1 standard normal), 0, 0.
"""
import os, sys, numpy as np
from PIL import Image
from scipy import ndimage as ndi

src, out = sys.argv[1], sys.argv[2]
img = np.asarray(Image.open(src).convert('RGB'))
H, W = img.shape[:2]
yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)

def smooth_noise(scale, seed):
    r = np.random.default_rng(seed).random((H // scale + 2, W // scale + 2)).astype(np.float32)
    return ndi.zoom(r, scale, order=3)[:H, :W]

def cells(scale):
    return ndi.zoom(np.random.default_rng(11).random((H // scale + 2, W // scale + 2)).astype(np.float32), scale, order=1)[:H, :W]

cx, cy = W * 0.62, H * 0.45
blob = np.exp(-(((xx - cx) / (W * 0.42)) ** 2 + ((yy - cy) / (H * 0.38)) ** 2))
gust = np.clip(blob * (0.55 + 0.9 * smooth_noise(90, 3)), 0, 1)
gust *= np.clip((H * 0.92 - yy) / (H * 0.35), 0.15, 1)

a = np.stack([gust, smooth_noise(40, 7), cells(9), cells(13)], -1).astype(np.float32)
lottery = (np.random.default_rng(5).random((H, W)) < 0.5).astype(np.float32)
grain = np.random.default_rng(1).standard_normal((H, W, 1)).astype(np.float32)[..., 0]
b = np.stack([lottery, grain, np.zeros_like(grain), np.zeros_like(grain)], -1).astype(np.float32)

d = os.path.join(out, '%dx%d' % (W, H))
os.makedirs(d, exist_ok=True)
a.astype('<f4').tofile(os.path.join(d, 'a.f32'))
b.astype('<f4').tofile(os.path.join(d, 'b.f32'))
print('wrote', d)
