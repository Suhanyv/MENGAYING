import numpy as np
from PIL import Image

before = np.array(Image.open(r"F:\temp\shot-before.png").convert("RGB"), dtype=np.int16)
after = np.array(Image.open(r"F:\temp\shot-after.png").convert("RGB"), dtype=np.int16)
diff = np.abs(after - before).sum(axis=2)

# 分区：画布区 x[60..880] y[35..900]，右面板 x[880..]
canvas = diff[35:900, 60:880]
right = diff[:, 880:]
print(f"画布区变化像素: {(canvas > 60).sum()}")
print(f"右面板变化像素: {(right > 60).sum()}")

# 画布区内深色笔迹
sub = after[35:900, 60:880]
dark = ((sub < 100).all(axis=2)) & (canvas > 60)
ys, xs = np.where(dark)
print(f"画布区深色笔迹: {len(xs)} px")
if len(xs):
    # 图像坐标 → 画布区左上 (60,35)，窗口原点 (51,51)；期望圆心窗口坐标 (612.5, 466.5)
    sx, sy = xs + 60, ys + 35
    print(f"深色笔迹范围: x[{sx.min()}..{sx.max()}] y[{sy.min()}..{sy.max()}]")
    dist = np.sqrt((sx - 612.5) ** 2 + (sy - 466.5) ** 2)
    print(f"距期望圆心: {dist.min():.0f}~{dist.max():.0f}px（期望 ~125..175 圆环）")

# 画布区变化最密集的位置
dys, dxs = np.where(canvas > 60)
if len(dxs):
    print(f"画布区变化密集点质心: ({dxs.mean()+60:.0f}, {dys.mean()+35:.0f})")
    print(f"画布区变化范围: x[{dxs.min()+60}..{dxs.max()+60}] y[{dys.min()+35}..{dys.max()+35}]")
