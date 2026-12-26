"""Bake the window-light response and normals of Forma's original ceramic model.

Offline artwork tool, not a build dependency. Run with Python 3.13, bpy 5.2,
numpy, Pillow and OpenEXR. No system fonts or external models are needed.
"""
from pathlib import Path
import os, math, time, argparse
os.environ.setdefault('OMP_NUM_THREADS','6')
import bpy
from mathutils import Vector
from math import sin, cos, pi
import numpy as np
from PIL import Image
import OpenEXR
D=Path(__file__).resolve().parents[2]
parser=argparse.ArgumentParser()
parser.add_argument('--part', choices=['bank','joint','return','button','fader','switch','pack'], required=True)
parser.add_argument('--proof',action='store_true')
parser.add_argument('--spp',default=72,type=int)
parser.add_argument('--cpu',action='store_true')
parser.add_argument('--dark',action='store_true')
parser.add_argument('--dest',type=Path)
args=parser.parse_args()
# Blender resolves render paths against the startup file, while Python
# resolves relative paths against the working directory.
base=D/'artifacts/forma-ui-polish/ceramic'
out=(args.dest or base/('graphite' if args.dark else 'lighting')).resolve()
out.mkdir(exist_ok=True,parents=True)

# width/height of the photographed opening in texels, including all keys.
# The exterior pad also captures the cast shadow and light on the lip.
tiles={
    'bank': (480,80,16),
    'return': (192,80,16),
    'button': (160,80,16),
    'fader': (64,80,16),
    'switch': (144,64,12),
}
ATLAS_W, ATLAS_H = 1024, 1976

def pack():
    field=Image.new('RGBA',(ATLAS_W,ATLAS_H),(192,128,128,0))
    for name,(w,h,pad) in tiles.items():
        tw=w+2*pad; th=h+2*pad
        for i in range(66 if name=='switch' else 7):
            tile=Image.open(out/f'{name}-{i:02}.png').convert('RGBA')
            assert tile.size==(tw,th)
            if name=='switch':
                x,y=(i%6)*tw,784+(i//6)*th
            else:
                x,y={'bank':0,'return':512,'button':736,'fader':928}[name],i*112
            assert x+tw<=ATLAS_W and y+th<=ATLAS_H
            field.paste(tile,(x,y))
    # Keep just the 16 texels on each side affected by the adjacent key.
    # Index the contact patch by the ordered pair of depths (left, right).
    for i in range(49):
        patch=Image.open(out/f'joint-{i:02}.png').convert('RGBA')
        assert patch.size==(32,112)
        field.paste(patch, ((i%32)*32,1752+(i//32)*112))
    path=D/'crates/forma-gpui/src/surface_material'/('graphite.png' if args.dark else 'porcelain.png')
    field.save(path,compress_level=9)
    print(path, path.stat().st_size)

if args.part=='pack':
    pack()
    raise SystemExit

bpy.ops.wm.read_factory_settings(use_empty=True)
S=bpy.context.scene
S.render.engine='CYCLES'
cyc=bpy.context.preferences.addons["cycles"].preferences
if not args.cpu:
    try:
        cyc.compute_device_type='OPTIX'
        cyc.refresh_devices()
        for d in cyc.devices: d.use=d.type=='OPTIX'
        if not any(d.use for d in cyc.devices):
            cyc.compute_device_type='CUDA';cyc.refresh_devices()
            for d in cyc.devices:d.use=d.type=='CUDA'
        S.cycles.device='GPU'
        print([(d.name,d.type,d.use) for d in cyc.devices],flush=True)
    except Exception as e:print('GPU error',e,flush=True)
S.render.resolution_percentage=100

w,h,pad=tiles['bank' if args.part=='joint' else args.part]
factor=2
S.render.resolution_x=(w+2*pad)*factor
S.render.resolution_y=(h+2*pad)*factor
S.render.fps=60
S.render.use_persistent_data=True
S.cycles.samples=args.spp
S.cycles.use_denoising=True
S.cycles.denoiser='OPENIMAGEDENOISE' if args.cpu else 'OPTIX'
S.cycles.max_bounces=5
S.cycles.diffuse_bounces=3
S.cycles.glossy_bounces=3
S.cycles.sample_clamp_indirect=4
S.cycles.use_adaptive_sampling=True
S.cycles.adaptive_threshold=.026
S.cycles.seed=7
S.render.film_transparent=False
S.render.threads_mode='FIXED'
S.render.threads=10
S.view_settings.view_transform='AgX'
S.view_settings.look='AgX - Medium Low Contrast' if args.dark else 'AgX - Medium High Contrast'
S.view_settings.exposure=-1.64 if args.dark else .59
S.world=bpy.data.worlds.new("Diffuse studio fill")
S.world.use_nodes=True
bg=S.world.node_tree.nodes['Background']
bg.inputs['Color'].default_value=(0.86,0.91,1.,1.)
bg.inputs['Strength'].default_value=.54
C=S.collection.objects
def mat(name,rgb,rough=.3,coat=.13,grain=False):
    m=bpy.data.materials.new(name)
    m.use_nodes=True
    n=m.node_tree.nodes; l=m.node_tree.links
    p=n.get('Principled BSDF')
    p.inputs["Base Color"].default_value=(*rgb,1.)
    p.inputs["Roughness"].default_value=rough
    p.inputs["IOR"].default_value=1.49
    p.inputs["Coat Weight"].default_value=coat
    p.inputs["Coat Roughness"].default_value=.143
    if not grain:p.inputs['Specular IOR Level'].default_value=.055
    p.inputs["Metallic"].default_value=0
    if grain:
        coords=n.new("ShaderNodeTexCoord")
        tex=n.new("ShaderNodeTexNoise")
        tex.inputs["Scale"].default_value=76
        tex.inputs["Detail"].default_value=2
        tex.inputs["Roughness"].default_value=.48
        l.new(coords.outputs["Object"],tex.inputs["Vector"])
        bump=n.new('ShaderNodeBump')
        bump.inputs['Strength'].default_value=.125
        bump.inputs['Distance'].default_value=.0017
        l.new(tex.outputs['Fac'],bump.inputs['Height'])
        l.new(bump.outputs['Normal'],p.inputs['Normal'])
        ramp=n.new('ShaderNodeMapRange')
        ramp.inputs['To Min'].default_value=rough-.04
        ramp.inputs['To Max'].default_value=rough+.055
        l.new(tex.outputs['Fac'],ramp.inputs['Value'])
        l.new(ramp.outputs['Result'],p.inputs['Roughness'])
    return m
ceramic=(.037,.035,.034) if args.dark else (.761,.701,.596)
body=mat("Kaolin • satin",ceramic,.37,.095,True)
glaze=mat("Kaolin • clear glaze",(.086,.081,.077) if args.dark else (.829,.777,.67),.286 if args.dark else .223,.219 if args.dark else .32,True)
groove=mat("Kaolin • recessed satin",(.026,.025,.024) if args.dark else (.739,.678,.561),.37,.13,True)
if args.dark and args.part=='switch':
    # Same mineral finish as the keys, with a paler pigment on the moving cap.
    glaze=mat("Porcelain • thumb",(.505,.485,.455),.242,.28,True)
ink=mat("Inlaid warm graphite",(.021,.020,.017),.57,.00)
quiet=mat("Inlaid mineral grey",(.083,.075,.063),.54,.013)
def link(name,data,x=0.,y=0.,z=0.,parent=None):
    ob=bpy.data.objects.new(name,data)
    C.link(ob)
    if parent is not None:ob.parent=parent
    ob.location=(x,y,z)
    return ob
def mesh(name,verts,faces,material,parent=None,smoothed=True):
    data=bpy.data.meshes.new(name)
    data.from_pydata(verts,[],faces)
    data.materials.append(material)
    data.update()
    for face in data.polygons:face.use_smooth=smoothed
    return link(name,data,parent=parent)
def flat(xa,xb,ya,yb,z=0,material=body):
    if xb-xa<1e-6 or yb-ya<1e-6:return
    mesh("Plane",[(xa,ya,z),(xb,ya,z),(xb,yb,z),(xa,yb,z)],[(0,1,2,3)],material,None,False)
def ring(cx,cy,w,h,r,z,steps=16):
    # Counter-clockwise from the right side, starting in the NE corner.
    radii=[r]*4 if isinstance(r,(int,float)) else r
    result=[]
    for i,(sx,sy) in enumerate([(1,1),(-1,1),(-1,-1),(1,-1)]):
        rad=max(.00002,min(radii[i],w*.5-.00001,h*.5-.00001))
        for j in range(steps+1):
            t=(i+j/steps)*pi*.5
            result.append((cx+sx*(w*.5-rad)+rad*cos(t),cy+sy*(h*.5-rad)+rad*sin(t),z))
    return result
def surface(name,rings,material,parent=None,cap=True,reverse=False):
    n=len(rings[0]); v=[];f=[]
    for k,points in enumerate(rings):
        v.extend(points)
        if k==0: continue
        i=(k-1)*n
        for j in range(n):
            a=i+j; b=i+(j+1)%n
            f.append((a,b,b+n,a+n))
    if cap:f.append(tuple(range(len(v)-n,len(v))))
    if reverse:f=[tuple(reversed(face)) for face in f]
    return mesh(name,v,f,material,parent)
def well(x,y,w,h,r,ymin,ymax,d=.205):
    pad=.22
    xa=x-w/2-pad;xb=x+w/2+pad;ya=y-h/2-pad;yb=y+h/2+pad
    assert ya>=ymin-.001 and yb<=ymax+.001,(y,ya,yb,ymin,ymax)
    flat(-35,xa,ymin,ymax);flat(xb,35,ymin,ymax)
    flat(xa,xb,ymin,ya);flat(xa,xb,yb,ymax)
    def outer(delta,z):return ring(x,y,w+2*delta,h+2*delta,max(.0001,r+delta),z)
    rings=[ring(x,y,w+2*pad,h+2*pad,.0001,0),outer(.146,0),outer(.114,0)]
    s=.10
    for j in range(12):
        u=pi*.5*j/11
        rings.append(outer(s*(1-sin(u)),-s*(1-cos(u))))
    rings.append(outer(0,-d+.069))
    for j in range(10):
        u=pi*.5*j/9
        rings.append(outer(-.068*(1-cos(u)),-d+.068*(1-sin(u))))
    rings.append(outer(-.108,-d))
    ob=surface("Glazed recess",rings,body)
    ob.data.materials.append(groove)
    for face in ob.data.polygons:
        if face.center.z < -.102:face.material_index=1
    return ob
def key(name,x,y,w,h,r,parent,arc=.115):
    def edge(inset,z):
        rr=[max(.0001,r0-inset) for r0 in (r if isinstance(r,list) else [r]*4)]
        return ring(x,y,w-2*inset,h-2*inset,rr,z)
    s=min(arc,h*.24)
    rings=[edge(.087,-.215),edge(.038,-.203),edge(.012,-.172),edge(0,-.135),edge(0,-s)]
    for i in range(1,13):
        phi=i/12*pi/2
        rings.append(edge(s*(1-cos(phi)),s*(sin(phi)-1)))
    rings.append(edge(s+.048,.0025))
    rings.append(edge(s+.105,.004))
    return surface(name,rings,glaze,parent)

def area(name,location,focus,power,w,h,tint):
    data=bpy.data.lights.new(name,'AREA')
    data.energy=power;data.shape='RECTANGLE'
    data.size=w;data.size_y=h;data.color=tint
    light=link(name,data,*location)
    light.rotation_euler=(Vector(focus)-light.location).to_track_quat('-Z','Y').to_euler()
    return light
area('North window',(-6.7,7.7,9.5),(1.5,0,0),2350,8.4,10.5,(1.0,.969,.924))
area('Broad return',(8.8,1.3,10.4),(3.9,-1,0),510,6.2,11.5,(.88,.932,1))
area('Glaze strip',(-2,9.2,4.3),(2,0,0),625,13,.76,(1,.976,.935))
area('Window glint',(-5.8,7.5,4.8),(5.0,-1.,.3),168,1.25,4.35,(1.,.983,.957))
area('Skylight',(5.4,6.7,4.4),(5.2,-2.,0),135,1.7,4.9,(.952,.98,1.))
def parent(name,x,y,z=0):
    return link(name,None,x,y,z)

layer=S.view_layers[0]
layer.use_pass_normal=True
aov=layer.aovs.add()
aov.name='Occupancy'
aov.type='VALUE'
for material, coverage in [(body,0.), (groove,1.), (glaze,1.)]:
    n=material.node_tree.nodes.new('ShaderNodeOutputAOV')
    n.aov_name='Occupancy'
    n.inputs['Value'].default_value=coverage

theta=17*pi/180
cx=3.84
cy=-.4
camdata=bpy.data.cameras.new("Orthographic calibration")
cam=link("Camera",camdata); S.camera=cam
camdata.type='ORTHO'
unit=1./h
camdata.ortho_scale=max(w+2*pad,h+2*pad)*unit
cam.location=(cx,cy-35*sin(theta),35*cos(theta))
cam.rotation_euler=(theta,0,0)
camdata.clip_start=.2; camdata.clip_end=200.
height=1./cos(theta)
width=w/h
# Real surface surrounding the control, without a visible frame.
def add_control():
    items=[]
    if args.part in {'button','fader'}:
        flat(-35,35,-35,35)
        ob=parent("Cap",cx,cy)
        radius=.30 if args.part=='button' else .275
        key("Cap",0,0,width,height,radius,ob,.103 if args.part=='button' else .159)
        items.append(ob)
    elif args.part=='return':
        well(cx,cy,width,height,.5,-35,35)
        ob=parent("Return spring",cx,cy)
        key("Reset",0,0,width-.047,height-.046,.471,ob)
        items.append(ob)
    elif args.part in ('bank','joint'):
        well(cx,cy,width,height,.339,-35,35)
        step=width/3
        for i in range(3):
            a=.303 if i==0 else .048
            b=.303 if i==2 else .048
            # Centre every gap on the exact pitch. Only the outer keys
            # give up room for the curved wall of the continuous well.
            rim=.022 if i!=1 else 0.
            ob=parent("Cap",cx+(step-rim/2)*(i-1),cy)
            key("Key",0,0,step-.017-rim,height-.044,[b,a,a,b],ob,.082)
            items.append(ob)
    elif args.part=='switch':
        well(cx,cy,width,height,height/2,-35,35,d=.232)
        ob=parent("Porcelain",cx,cy)
        rings=[]
        for r,h in [(.33,-.22),(.395,-.19),(.466,-.11),(.478,-.04),(.477,.015),(.467,.072),(.442,.113),(.405,.147),(.367,.167),(.32,.177),(.278,.179),(.235,.176),(.182,.169),(.131,.162),(.086,.157),(.034,.155)]:
            rings.append(ring(0,0,r*2,r*2,r,h,24))
        surface("Porcelain thumb",rings,glaze,ob)

        items.append(ob)
    return items

def photo(index):
    filename=out/(args.part+'.exr')
    S.render.filepath=str(filename)
    S.render.image_settings.media_type='MULTI_LAYER_IMAGE'
    S.render.image_settings.file_format='OPEN_EXR_MULTILAYER'
    S.render.image_settings.color_depth='16'
    S.render.image_settings.exr_codec='ZIP'
    bpy.ops.render.render(write_still=True)
    S.render.image_settings.media_type='IMAGE'
    S.render.image_settings.file_format='PNG'
    S.render.image_settings.color_mode='RGB'
    S.render.image_settings.color_depth='16'
    S.render.image_settings.compression=5
    name=out/f'{args.part}-film-{index:02}.png'
    bpy.data.images["Render Result"].save_render(filepath=str(name),scene=S)
    rgb=np.asarray(Image.open(name).convert('RGB'),np.float32)
    # Luminance in the AgX view transform used by the concept film.
    value=rgb@np.array([.2126,.7152,.0722],np.float32)
    return value

def downsample(data):
    y,x,c=data.shape
    data=data.reshape(y//factor,factor,x//factor,factor,c).mean(axis=(1,3))
    delta=data[:,:,0]
    mid=96 if args.dark else 192
    data[:,:,0]=mid+np.sign(delta)*np.sqrt(np.abs(delta)*np.where(delta<0.,mid,255.-mid))
    return Image.fromarray(np.clip(np.rint(data),0,255).astype('uint8'))

def record(index,reference):
    value=photo(index)
    with OpenEXR.File(str(out/(args.part+'.exr')),separate_channels=True) as f:
        channels={name:value for part in f.parts for name,value in part.channels.items()}
        if index==0:print(list(channels))
        def ch(s):
            return next(v.pixels.astype('f') for k,v in channels.items() if k.endswith(s))
        nx,ny=ch('Normal.X'),ch('Normal.Y')
        coverage=ch('Occupancy.X')
    # The unlit panel is removed so its colour and brightness can come
    # from the live material instead of a rectangular snapshot.
    delta=value-reference
    delta=np.where((np.abs(delta)<1.9)&(coverage<.01),0.,delta)
    # Compand after downsampling so a fraction of a code value can still
    # describe broad, low-contrast reflections on the almost flat surface.
    data=np.stack((delta,128.+127.*nx,128.-127.*ny,255.*coverage),axis=-1)
    if args.part=='joint':
        data=data[:,160*factor:192*factor,:]
    tex=downsample(data)
    tex.save(out/f'{args.part}-{index:02}.png')
    print(index, 'radiance',round(float(value.min())),round(float(value.max())),
          'delta',round(float(delta.min())),round(float(delta.max())),
          'occupied',round(float(coverage.mean()),3),flush=True)

flat(-35,35,-35,35)
reference=photo(-1)
bpy.data.objects.remove(bpy.data.objects['Plane'], do_unlink=True)
objects=add_control()
if args.part in ['button','fader']:
    # Shorter bottom than a spring key, so the cap never floats above the panel.
    for item in objects:
        for part in item.children:
            for vert in part.data.vertices:
                if vert.co.z<-.155:vert.co.z=-.155
if args.part=='joint':
    for i in ([0,6,42,48] if args.proof else range(49)):
        for ob,level in zip(objects,(i//7,i%7,i%7)):
            depth=level/6.
            ob.location.z=.110-.137*depth
            ob.rotation_euler.x=-.014*max(0,3*depth-2)
        record(i,reference)
elif args.part=='switch':
    for i in ([0,16,32,49] if args.proof else range(66)):
        ob=objects[0]
        ob.location.x=cx+(i%33/32-.5)*(width-height)
        ob.location.z=-.066*(i//33)
        record(i,reference)
else:
    for i in ([0,4,6] if args.proof else range(7)):
        depth=i/6.
        for ob in objects:
            ob.location.z=(
                .110-.137*depth if args.part=='bank' else
                .122-.139*depth if args.part=='return' else .146-.105*depth
            )
            ob.rotation_euler.x=-.014*max(0,3*depth-2)
        record(i,reference)
