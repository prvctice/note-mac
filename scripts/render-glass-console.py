"""Amber optical glass, revised from the user's material photograph.
Real shallow undulations bend the studio reflections; no applied image texture.
"""
import bpy, math, os
from mathutils import Vector
ROOT=os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
bpy.ops.object.select_all(action='SELECT');bpy.ops.object.delete(use_global=False)
scene=bpy.context.scene;scene.render.engine='CYCLES';scene.cycles.samples=96;scene.cycles.use_denoising=True
scene.render.resolution_x=1840;scene.render.resolution_y=760;scene.render.resolution_percentage=100
scene.render.image_settings.file_format='PNG';scene.render.image_settings.color_mode='RGBA';scene.render.film_transparent=True
scene.cycles.film_transparent_glass=True;scene.cycles.film_transparent_roughness=.2
scene.world.color=(.12,.10,.065);scene.view_settings.view_transform='AgX'
m=bpy.data.materials.new('Yellow smoke cast glass');m.use_nodes=True
p=m.node_tree.nodes.get('Principled BSDF');p.inputs['Base Color'].default_value=(.82,.60,.24,1);p.inputs['Roughness'].default_value=.095;p.inputs['Transmission Weight'].default_value=1;p.inputs['IOR'].default_value=1.46
# Cast top surface: broad shallow folds, eased down at the restrained perimeter.
nx,ny=160,72;verts=[];faces=[]
for j in range(ny+1):
 y=(j/ny-.5)*3.75
 for i in range(nx+1):
  x=(i/nx-.5)*9.2
  edge=min(1,(1-abs(x)/4.6)*6,(1-abs(y)/1.875)*6);edge=max(0,edge)
  fold1=.075*math.exp(-((y-.45-.28*math.sin(x*.7))/.27)**2)
  fold2=-.06*math.exp(-((y+.82-.36*math.sin(x*.55+.4))/.30)**2)
  wave=.022*math.sin(x*.8+y*1.2)
  verts.append((x,y,.13+(fold1+fold2+wave)*edge))
for j in range(ny):
 for i in range(nx):
  a=j*(nx+1)+i;faces.append((a,a+1,a+nx+2,a+nx+1))
mesh=bpy.data.meshes.new('Shallow cast optical waves');mesh.from_pydata(verts,[],faces);mesh.update();o=bpy.data.objects.new('Amber smoked faceplate',mesh);scene.collection.objects.link(o)
o.data.materials.append(m)
for f in mesh.polygons:f.use_smooth=True
sol=o.modifiers.new('Glass thickness','SOLIDIFY');sol.thickness=.22
bev=o.modifiers.new('Soft arris only','BEVEL');bev.width=.018;bev.segments=4;bev.limit_method='ANGLE'

def area(name,loc,power,color,size,sy):
 bpy.ops.object.light_add(type='AREA',location=loc);l=bpy.context.object;l.name=name;l.data.energy=power;l.data.color=color;l.data.shape='DISK';l.data.size=size;l.data.size_y=sy;l.rotation_euler=(Vector((0,0,0))-l.location).to_track_quat('-Z','Y').to_euler()
area('Broad champagne reflection',(-1,4,5),520,(1,.85,.55),9,1.6)
area('Soft honey lower reflection',(1,-3,4),320,(1,.68,.27),7,.8)
area('Dim warm fill',(-5,1,3),70,(1,.92,.72),6,3)
bpy.ops.object.camera_add(location=(0,0,15));cam=bpy.context.object;cam.rotation_euler=(0,0,0);cam.rotation_euler=(Vector((0,0,0))-cam.location).to_track_quat('-Z','Y').to_euler();cam.data.type='ORTHO';cam.data.ortho_scale=9.28;scene.camera=cam
scene.render.filepath=os.path.join(ROOT,'assets/ui/glass/amber-faceplate.png')
bpy.ops.wm.save_as_mainfile(filepath=os.path.join(ROOT,'docs/menu-design/models/amber-faceplate.blend'))
bpy.ops.render.render(write_still=True)
