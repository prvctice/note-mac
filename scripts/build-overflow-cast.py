"""Export the authorized portfolio cast with original rigs and corrected textures."""
import bpy,os
ROOT=os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
# The portfolio's models are not in this repo: point NOTE_CAST_SOURCE at the folder that holds them.
SOURCE=os.environ.get('NOTE_CAST_SOURCE') or os.path.join(os.path.expanduser('~'),'Documents/3dportfolio/public/models')
OUT=os.path.join(ROOT,'assets/walk/cast');os.makedirs(OUT,exist_ok=True)
models=[('human','Meshy_AI_animetim_biped_Meshy_AI_Meshy_Merged_Animations.glb','texture_0_new.webp'),('artist','tim_artist.glb',None),('business','tim_business.glb',None),('cat','tim_cat.glb','texture_cat.webp'),('strong','tim_strong.glb',None)]
for key,filename,texture in models:
 bpy.ops.wm.read_factory_settings(use_empty=True)
 bpy.ops.import_scene.gltf(filepath=os.path.join(SOURCE,filename))
 for obj in list(bpy.context.scene.objects):
  if obj.type!='MESH':continue
  for mat in obj.data.materials:
   mat.use_nodes=True;bsdf=mat.node_tree.nodes.get('Principled BSDF')
   if not bsdf:continue
   if texture:
    tex=mat.node_tree.nodes.new('ShaderNodeTexImage');tex.image=bpy.data.images.load(os.path.join(SOURCE,texture),check_existing=True)
    mat.node_tree.links.new(tex.outputs['Color'],bsdf.inputs['Base Color'])
   for link in list(bsdf.inputs['Emission Color'].links):mat.node_tree.links.remove(link)
   bsdf.inputs['Emission Color'].default_value=(0,0,0,1);bsdf.inputs['Emission Strength'].default_value=0
   bsdf.inputs['Roughness'].default_value=1;bsdf.inputs['Metallic'].default_value=0
  bpy.context.view_layer.objects.active=obj
  mod=obj.modifiers.new('Crowd LOD','DECIMATE');mod.ratio=.38
  while obj.modifiers.find(mod.name)>0:bpy.ops.object.modifier_move_up(modifier=mod.name)
  bpy.ops.object.modifier_apply(modifier=mod.name)
 bpy.ops.export_scene.gltf(filepath=os.path.join(OUT,key+'.glb'),export_format='GLB',export_animations=True)
 print('CAST_EXPORTED',key,flush=True)
