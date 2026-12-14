"""Build photo-calibrated goldfish bodies in Blender, retaining projected UVs.
Run with Blender --background --python model-fish.py -- output.json.
The photographic atlas is the material; these are closed anatomical volumes,
not a generic ellipsoid with a fish picture placed over it.
"""
import bpy, math, json, sys
from mathutils import Vector
bpy.ops.object.select_all(action='SELECT')
bpy.ops.object.delete(use_global=False)
# u, silhouette top/bottom (image coordinates), lateral half-width / total length.
profiles = [
[(.080,.490,.520,.004),(.093,.452,.561,.018),(.12,.402,.594,.035),(.17,.353,.625,.055),(.23,.312,.636,.066),(.30,.310,.630,.071),(.37,.332,.604,.063),(.44,.365,.571,.049),(.51,.395,.546,.029),(.563,.403,.515,.019)],
[(.138,.480,.530,.005),(.153,.416,.586,.025),(.19,.350,.642,.055),(.24,.295,.700,.082),(.30,.263,.753,.105),(.37,.278,.787,.120),(.43,.306,.782,.105),(.48,.367,.707,.076),(.525,.399,.626,.046),(.56,.404,.552,.023)],
[(.100,.405,.449,.004),(.116,.367,.520,.023),(.15,.318,.552,.042),(.20,.277,.596,.062),(.27,.263,.608,.075),(.34,.278,.592,.070),(.40,.309,.553,.054),(.46,.333,.511,.036),(.505,.332,.478,.024),(.55,.324,.437,.019)],
[(.10,.394,.455,.005),(.122,.365,.522,.023),(.17,.302,.558,.041),(.24,.272,.580,.058),(.31,.275,.572,.062),(.39,.321,.558,.055),(.48,.368,.526,.031),(.59,.358,.469,.018)],
[(.104,.410,.485,.008),(.124,.376,.555,.025),(.18,.309,.610,.048),(.25,.295,.616,.064),(.33,.277,.609,.068),(.43,.301,.559,.052),(.51,.356,.529,.030),(.62,.381,.505,.020)],
[(.141,.413,.496,.009),(.168,.330,.579,.033),(.22,.269,.634,.065),(.29,.232,.757,.090),(.37,.247,.818,.115),(.43,.290,.802,.110),(.49,.342,.685,.066),(.56,.367,.584,.025)]
]

def sample(points,u):
    if u <= points[0][0]:return points[0][1:]
    for a,b in zip(points,points[1:]):
        if u <= b[0]:
            t=(u-a[0])/(b[0]-a[0]); t=t*t*(3-2*t)
            return [a[j]+(b[j]-a[j])*t for j in range(1,4)]
    return points[-1][1:]
models=[]
for cell,profile in enumerate(profiles):
    verts=[];uv=[];faces=[];N=80;M=48
    for i in range(N+1):
        u=profile[0][0]+(profile[-1][0]-profile[0][0])*i/N
        top,bottom,width=sample(profile,u)
        center=1-(top+bottom)*.5;radius=(bottom-top)*.5
        for j in range(M):
            angle=j/M*math.tau
            v=center+radius*math.sin(angle)
            z=width*4.2*math.cos(angle)
            verts.append(((u-.35)*4.2,(v-.5)*1.866667,z))
            uv.append((u,v))
    for i in range(N):
        for j in range(M):
            a=i*M+j;b=i*M+(j+1)%M;c=(i+1)*M+(j+1)%M;d=(i+1)*M+j
            faces.extend([(a,c,b),(a,d,c)])
    faces.append(tuple(range(M-1,-1,-1)));faces.append(tuple(N*M+j for j in range(M)))
    mesh=bpy.data.meshes.new('Anatomy');mesh.from_pydata(verts,[],faces);mesh.update()
    ob=bpy.data.objects.new('Goldfish_'+str(cell),mesh);bpy.context.collection.objects.link(ob)
    layer=mesh.uv_layers.new(name='Photographic_projection')
    for poly in mesh.polygons:
        poly.use_smooth=True
        for li in poly.loop_indices:layer.data[li].uv=uv[mesh.loops[li].vertex_index]
    mesh.calc_loop_triangles()
    models.append({'positions':[round(c,6) for v in mesh.vertices for c in v.co],
      'normals':[round(c,6) for v in mesh.vertices for c in v.normal],
      'uv':[round(c,6) for pair in uv for c in pair],
      'indices':[i for tri in mesh.loop_triangles for i in tri.vertices],
      'profile':profile})
output=sys.argv[sys.argv.index('--')+1]
with open(output,'w') as f:json.dump(models,f,separators=(',',':'))
bpy.ops.wm.save_as_mainfile(filepath=output.replace('.json','.blend'))
print('Exported',len(models),'photo-calibrated fish bodies to',output)
