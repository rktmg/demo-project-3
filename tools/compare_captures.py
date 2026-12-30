"""Measures the gap between the Rust Studio frames and the original's captures (5 themes x 5 views + Dashboard).
Usage: cargo run --release -p yamaar-gui-tests --example theme_dump -- DUMP_DIR ; python3 tools/compare_captures.py CAPTURE_DIR DUMP_DIR
CAPTURE_DIR holds the original's PNGs (workspace-<Theme>.png ...; they are not part of this repository). Needs Pillow + numpy."""
import sys
from PIL import Image
import numpy as np
S=sys.argv[1].rstrip('/')+'/'
D=sys.argv[2].rstrip('/')
names=['Graphite_Pro','Midnight_Blue','Aurora_Purple','Emerald_Studio','Clean_Light']
views=[('workspace',0),('MIDI_Editor',2),('Plugins',3),('Audio_Editor',4),('Beat_Station',5)]
regions={'header':(0,0,1480,52),'rail+side':(0,52,369,876),'toolbar+clip':(369,52,1480,120),'tracks':(369,120,1480,551),'tabs':(325,551,1480,586),'lower':(325,586,1480,876),'footer':(0,876,1480,900)}
print('view/theme', *regions, 'whole')
for vn,pg in views:
  for k,tn in enumerate(names):
    o=np.asarray(Image.open(S+f'{vn}-{tn}.png').convert('RGB'),dtype=np.int32)
    r=np.fromfile(f'{D}/p{k}-page{pg}.rgb',dtype=np.uint8).reshape(900,1480,3).astype(np.int32)
    if o.shape!=r.shape: print(vn,tn,'size',o.shape); continue
    d=np.abs(o-r)
    out=[f'{d[y0:y1,x0:x1].mean():5.1f}' for (x0,y0,x1,y1) in regions.values()]
    print(f'{vn[:8]:8} {tn[:8]:8}',*out,f'{d.mean():5.2f}')

for k,tn in enumerate(names):
    o=np.asarray(Image.open(S+f'dashboard-{tn}.png').convert('RGB'),dtype=np.int32)
    r=np.fromfile(f'{D}/p{k}-dash.rgb',dtype=np.uint8).reshape(900,1480,3).astype(np.int32)
    print('dashboard',tn,f'{np.abs(o-r).mean():5.2f}')
