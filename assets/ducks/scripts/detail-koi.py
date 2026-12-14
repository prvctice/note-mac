"""Run inside Blender with pool-pets.blend open; add close-view details and export."""
import bpy, math, json
from pathlib import Path
from mathutils import Vector
scene = bpy.data.scenes['Vizi Koi']
bpy.context.window.scene = scene
for o in list(scene.objects):
    if o.name.startswith('Detail '): bpy.data.objects.remove(o, do_unlink=True)
mat=bpy.data.materials.get('Koi gill relief') or bpy.data.materials.new('Koi gill relief')
mat.diffuse_color=(.40,.34,.24,1)
def tube(name, points, radius, material):
    curve=bpy.data.curves.new(name,'CURVE');curve.dimensions='3D';curve.resolution_u=2
    curve.bevel_depth=radius;curve.bevel_resolution=2
    spline=curve.splines.new('POLY');spline.points.add(len(points)-1)
    for p,co in zip(spline.points,points): p.co=(*co,1)
    o=bpy.data.objects.new('Detail '+name,curve);scene.collection.objects.link(o);o.data.materials.append(material)
    return o
# Narrow opercular seams wrap the cheeks, with a modeled lip and paired barbels.
for side in [-1,1]:
    pts=[]
    for i in range(25):
        a=-.9+i/24*1.9
        pts.append((side*.203*math.cos(a),.34-.038*math.cos(a),.32+.196*math.sin(a)))
    tube('gill '+str(side),pts,.005,mat)
    tube('barbel '+str(side),[(side*.054,.682,.275),(side*.084,.706,.262),(side*.11,.692,.245)],.004,mat)
tube('lip',[(.047*math.cos(i/32*math.tau),.706+.008*math.sin(i/32*math.tau),.30+.027*math.sin(i/32*math.tau)) for i in range(33)],.009,mat)
# Retain explicit fin/body material identifiers in the existing roughness channel.
verts=[];indices=[];dg=bpy.context.evaluated_depsgraph_get()
for obj in scene.objects:
    if obj.type not in {'MESH','CURVE'}: continue
    ev=obj.evaluated_get(dg);mesh=ev.to_mesh();mesh.calc_loop_triangles()
    normal_matrix=obj.matrix_world.to_3x3().inverted().transposed()
    offset=len(verts)//10
    for v in mesh.vertices:
        p=obj.matrix_world@v.co;n=(normal_matrix@v.normal).normalized()
        if obj.name=='Kohaku koi': color=(.86,.84,.72);rough=.32
        elif 'fin' in obj.name.lower() or obj.name=='Fan tail': color=(.64,.69,.52);rough=.65
        elif 'eye' in obj.name.lower():color=(.005,.008,.006);rough=.18
        else:color=(.40,.34,.24);rough=.42
        verts.extend([round(x,6) for x in (*p,*n,*color,rough)])
    for tri in mesh.loop_triangles: indices.extend(offset+i for i in tri.vertices)
    ev.to_mesh_clear()
assert len(verts)//10<65536
root=Path(__file__).resolve().parents[1]  # assets/ducks
(root/'koi-mesh.json').write_text(json.dumps({'vertices':verts,'indices':indices},separators=(',',':')))
old=bpy.context.preferences.filepaths.save_version;bpy.context.preferences.filepaths.save_version=0
bpy.ops.wm.save_as_mainfile(filepath=str(root/'pool-pets.blend'))
bpy.context.preferences.filepaths.save_version=old
print('Koi export:',len(verts)//10,'vertices',len(indices)//3,'triangles')
