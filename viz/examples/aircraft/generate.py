#!/usr/bin/env python3
"""Generate a small original low-poly research aircraft GLB, without dependencies."""
import json, struct
from pathlib import Path

verts=[]; faces=[]; mats=[]
def tri(a,b,c,m):
    base=len(verts); verts.extend((a,b,c)); faces.append((base,base+1,base+2)); mats.append(m)
def prism(a,b,w,z0,z1,m):
    # tapered wing section around centerline axis x
    p=[(a,-w,z0),(b,-w*.5,z0),(b,w*.5,z0),(a,w,z0),
       (a,-w,z1),(b,-w*.5,z1),(b,w*.5,z1),(a,w,z1)]
    for f in [(0,1,5),(0,5,4),(1,2,6),(1,6,5),(2,3,7),(2,7,6),(3,0,4),(3,4,7),(4,5,6),(4,6,7)]:tri(*(p[i] for i in f),m)
def box(x0,x1,y0,y1,z0,z1,m):
    p=[(x0,y0,z0),(x1,y0,z0),(x1,y1,z0),(x0,y1,z0),(x0,y0,z1),(x1,y0,z1),(x1,y1,z1),(x0,y1,z1)]
    for f in [(0,2,1),(0,3,2),(4,5,6),(4,6,7),(0,1,5),(0,5,4),(1,2,6),(1,6,5),(2,3,7),(2,7,6),(3,0,4),(3,4,7)]:tri(*(p[i] for i in f),m)
# Forward is +X. Broad swept research wing, tailplanes, fuselage, canopy and sensor nose.
box(-2.7,2.4,-.22,.22,-.18,.18,0)
prism(-.55,1.5,3.5,-.08,.03,1)
prism(-2.35,-1.35,1.45,-.06,.10,2)
prism(-2.45,-1.55,.72,-.08,.32,3)
box(-.25,.55,-.16,.16,.18,.48,4)
box(2.35,2.75,-.10,.10,-.04,.04,5)
blob=bytearray()
for p in verts:blob.extend(struct.pack('<3f',*p))
pos_len=len(blob); index_offset=(pos_len+3)&~3; blob.extend(b'\0'*(index_offset-len(blob)))
for f in faces:blob.extend(struct.pack('<3H',*f))
doc={"asset":{"version":"2.0","generator":"viz-lang original aircraft generator"},"buffers":[{"byteLength":len(blob)}],
"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":pos_len,"byteStride":12,"target":34962},{"buffer":0,"byteOffset":index_offset,"byteLength":len(faces)*6,"target":34963}],
"accessors":[{"bufferView":0,"componentType":5126,"count":len(verts),"type":"VEC3"},{"bufferView":1,"componentType":5123,"count":len(faces)*3,"type":"SCALAR"}],
"materials":[{"name":n} for n in ["deep ocean","lagoon","sea glass","copper","canopy","sensor"]],
"meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1,"material":m} for m in sorted(set(mats))]}],

"nodes":[{"mesh":0}],"scenes":[{"nodes":[0]}],"scene":0}
j=json.dumps(doc,separators=(',',':')).encode();j+=b' ' *((-len(j))%4);blob+=b'\0'*((-len(blob))%4)
out=b'glTF'+struct.pack('<II',2,12+8+len(j)+8+len(blob))+struct.pack('<II',len(j),0x4e4f534a)+j+struct.pack('<II',len(blob),0x004e4942)+blob
Path(__file__).with_name('research_aircraft.glb').write_bytes(out)
