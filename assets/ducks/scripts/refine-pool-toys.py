"""Run in Blender with pool-pets.blend loaded. Export revised, editable pool toys."""
import bpy, math, json
from pathlib import Path
from mathutils import Vector
root=Path(__file__).resolve().parents[1]  # assets/ducks
source=bpy.data.scenes['Vizi Rubber Ducks']
for old in list(bpy.data.scenes):
 if old.name.startswith(('Vizi Pool Toys','Vizi Beach Ball')):bpy.data.scenes.remove(old)
scene=bpy.data.scenes.new('Vizi Pool Toys')
bpy.context.window.scene=scene
objects=[]
for original in source.objects:
 if original.type!='MESH': continue
 obj=original.copy();obj.data=original.data.copy();scene.collection.objects.link(obj);objects.append(obj)
 # Work in world coordinates so the whole molded shell stays continuous.
 for vert in obj.data.vertices:
  p=original.matrix_world@vert.co
  if 'shell' in original.name.lower():
   head=max(0,min(1,(p.z-.65)/.27));head=head*head*(3-2*head)
   p.x*=1.14*(1-head)+.97*head
   p.y*=1.07
   p.z+=head*.065
   if p.y<-.36:p.z+=.055*min(1,(-p.y-.36)/.3)
  elif 'bill' in original.name.lower():
   p.y=.51+(p.y-.51)*1.12;p.z=.85+(p.z-.85)*.8+.055
  else:
   p.x*=.97;p.y*=1.07;p.z+=.065
  vert.co=obj.matrix_world.inverted()@p
 if 'shell' in original.name.lower():
  dec=obj.modifiers.new('Realtime surface budget','DECIMATE');dec.ratio=.4

def material(name,color,rough):
 m=bpy.data.materials.new(name);m.diffuse_color=(*color,1);m.use_nodes=True
 bs=m.node_tree.nodes.get('Principled BSDF');bs.inputs['Base Color'].default_value=(*color,1);bs.inputs['Roughness'].default_value=rough
 return m
rubber=material('Warm molded yellow rubber',(.95,.63,.018),.4)
for o in objects:
 if 'shell' in o.name.lower():o.data.materials.clear();o.data.materials.append(rubber)
# Low, integrated molded wings, with three shallow feather ridges.
def ellipsoid(name,loc,scale,mat):
 bpy.ops.mesh.primitive_uv_sphere_add(segments=32,ring_count=16,location=loc)
 o=bpy.context.object;o.name=name;o.scale=scale;o.data.materials.append(mat)
 for p in o.data.polygons:p.use_smooth=True
 return o
for side in [-1,1]:
 wing=ellipsoid('Molded wing', (side*.365,-.13,.47),(.09,.28,.14),rubber);objects.append(wing)
 for i in range(3):
  ridge=ellipsoid('Wing feather ridge',(side*(.405-i*.004),-.16,.43+i*.05),(.028,.22-i*.02,.026),rubber);objects.append(ridge)

def export(objs,name):
 vertices=[];indices=[];dg=bpy.context.evaluated_depsgraph_get()
 for obj in objs:
  ev=obj.evaluated_get(dg);mesh=ev.to_mesh();mesh.calc_loop_triangles();nm=obj.matrix_world.to_3x3().inverted().transposed()
  # Split by material to keep beach-ball panel colors crisp along shared seams.
  cache={}
  for tri in mesh.loop_triangles:
   mat=mesh.materials[tri.material_index] if mesh.materials else rubber
   col=mat.diffuse_color[:3];rough=.4
   if mat.use_nodes:rough=mat.node_tree.nodes.get('Principled BSDF').inputs['Roughness'].default_value
   for vi in tri.vertices:
    key=(vi,tri.material_index)
    if key not in cache:
     v=mesh.vertices[vi];p=obj.matrix_world@v.co;n=(nm@v.normal).normalized();cache[key]=len(vertices)//10
     vertices.extend(round(x,6) for x in (*p,*n,*col,rough))
    indices.append(cache[key])
  ev.to_mesh_clear()
 assert len(vertices)//10<65536
 (root/name).write_text(json.dumps({'vertices':vertices,'indices':indices},separators=(',',':')))
 print(name,len(vertices)//10,'vertices',len(indices)//3,'triangles')
export(objects,'duck-v2-mesh.json')
# A welded six-panel inflatable, with subtly recessed seams and a molded valve.
ballScene=bpy.data.scenes.new('Vizi Beach Ball');bpy.context.window.scene=ballScene
colors=[(.85,.045,.035),(.91,.88,.73),(.018,.24,.62),(.91,.88,.73),(.97,.66,.025),(.91,.88,.73)]
mats=[material('Vinyl panel '+str(i),c,.34) for i,c in enumerate(colors)]
verts=[];faces=[];segments=120;rings=60
for j in range(rings+1):
 phi=math.pi*j/rings
 for i in range(segments):
  theta=2*math.pi*i/segments
  seam=math.exp(-(math.sin(theta*3)/.075)**2)
  r=.57-.0035*seam*math.sin(phi)
  verts.append((r*math.sin(phi)*math.cos(theta),r*math.sin(phi)*math.sin(theta),.70+r*math.cos(phi)))
for j in range(rings):
 for i in range(segments):faces.append((j*segments+i,j*segments+(i+1)%segments,(j+1)*segments+(i+1)%segments,(j+1)*segments+i))
mesh=bpy.data.meshes.new('Welded inflatable panels');mesh.from_pydata(verts,[],[tuple(reversed(f)) for f in faces]);mesh.update()
ball=bpy.data.objects.new('Beach ball',mesh);ballScene.collection.objects.link(ball)
for m in mats:mesh.materials.append(m)
for i,p in enumerate(mesh.polygons):p.material_index=(i%segments)//20;p.use_smooth=True
cap=ellipsoid('Circular valve patch',(0,0,1.267),(.072,.072,.008),mats[1])
valve=ellipsoid('Inflation valve',(0,0,1.275),(.028,.028,.008),mats[1])
export([ball,cap,valve],'beach-ball-mesh.json')
bpy.context.window.scene=scene
bpy.context.preferences.filepaths.save_version=0
bpy.ops.wm.save_as_mainfile(filepath=str(root/'pool-toys.blend'))
