"""Run from the crate root with a local OpenGL 3.3 driver, ModernGL and numpy.
Pass the comparison revision and a JSON output path. Never opens a player window.
"""
import subprocess
import sys, time, struct, re, statistics, json
from pathlib import Path
import moderngl as gl
import numpy as np
ctx=gl.create_standalone_context(require=330)
print(ctx.info['GL_RENDERER'])
ctx.blend_func=gl.ONE,gl.ONE_MINUS_SRC_ALPHA,gl.ONE_MINUS_DST_ALPHA,gl.ONE
rng=np.random.default_rng(42)
art=[ctx.texture((64,64),4,rng.integers(0,256,(64,64,4),dtype='u1').tobytes()) for _ in range(2)]
vs='#version 330\n#define NEW 1\n'
def source(rs,k):
    return vs+re.search('const '+k+r': &str = "(.*?)";',rs,re.S).group(1)
class Shader:
    def __init__(self,src,frag,tri):
        self.p=ctx.program(vertex_shader=source(src,'VERTEX'),fragment_shader=frag)
        buf=ctx.buffer(struct.pack('6f',-1,-1,3,-1,-1,3) if tri else struct.pack('8f',-1,-1,1,-1,-1,1,1,1))
        self.v=ctx.vertex_array(self.p,[(buf,'2f','corner')])
        self.tri=tri
    def draw(self,**params):
        for k,v in params.items():self.p[k].value=v
        self.v.render(gl.TRIANGLES if self.tri else gl.TRIANGLE_STRIP)
class Renderer:
    def __init__(self,path):
        src=path
        tri='gl.draw_arrays(glow::TRIANGLES, 0, 3)' in src
        self.fallback='fn covers(' not in src
        self.blend='gl.enable(glow::BLEND);' not in src.split('gpu.glass.float(gl, "whole", 1.0);')[1].split('finish(gl)')[0]
        self.l=Shader(src,source(src,'LIQUID'),tri)
        self.g=Shader(src,source(src,'GLASS'),tri)
        self.flat=Shader(src,vs+'out vec4 result; void main(){result=vec4(0.06,0.08,0.13,1.0);}',False)
        print('prefill',self.fallback,'blended',self.blend,'triangle',tri)
    def draw(self,t,light=0,wash=0,spread=-1,sheet=0,scale=1.,moving=True):
        w,h=dest.size
        x,y=w/scale,h/scale
        ctx.enable(gl.BLEND)
        dest.use()
        dest.clear(0,0,0,1)
        if self.fallback:self.flat.draw()
        if moving:
            low.use()
            ctx.disable(gl.BLEND)
            art[0].use(0);art[1].use(1)
            self.l.draw(GA=0,GB=1,view=(x,y,*low.size),T=t,R=spread,light=light,origin=(60,y-54))
            dest.use()
        if self.blend:ctx.enable(gl.BLEND)
        else:ctx.disable(gl.BLEND)
        low.color_attachments[0].use(0)
        self.g.draw(L=0,view=(h,scale),window=(x,y),whole=1.,gain=.78,veil=(.12,.11,.14,.29),light=light,wash=(.3,.54,.85,wash),scrolled=77.)
        ctx.enable(gl.BLEND)
        if sheet:
            for a,b,c,d in ([(85,50,x-105,y-170)] if sheet==2 else [])+[(90,y-110,x-108,96)]:
                ctx.viewport=(round((a-8)*scale),round((y-b-d-8)*scale),round((c+16)*scale),round((d+16)*scale))
                self.g.draw(whole=0.,box=(a,b,c,d),rad=16.,bending=.53,alpha=1.,shine=.67,glow=(.37,.64,.97,.18),gain=.9)
            ctx.viewport=(0,0,w,h)
old=Renderer(subprocess.check_output(['git','show',sys.argv[1]+':src/liquid.rs'],encoding='utf8'))
new=Renderer(Path('src/liquid.rs').read_text('utf8'))
def targets(w,h,scale):
    global dest,low
    def fbo(w,h):
        tex=ctx.texture((w,h),4)
        tex.repeat_x=tex.repeat_y=False
        return ctx.framebuffer([tex])
    dest=fbo(w,h)
    low=fbo(int(np.ceil(w/scale/4)),int(np.ceil(h/scale/4)))
def image(render,params):
    render.draw(**params)
    return np.frombuffer(dest.read(components=4),dtype='u1')
count=pixels=0
for w,h,s in [(760,520,1.),(1920,1032,1.),(1399,807,1.25),(2160,1440,1.5)]:
    targets(w,h,s)
    for i in range(12):
        args=dict(t=7.+i*.013,light=i%2,wash=0 if i%4<2 else .5,spread=-1 if i<6 else 200.*(i-6),sheet=i%3,scale=s)
        a=image(old,args); b=image(new,args)
        different=np.count_nonzero(a!=b)
        if different:raise AssertionError((w,h,i,different))
        count+=1
        pixels+=w*h
        time.sleep(.007)
    for f in [dest,low]:f.color_attachments[0].release();f.release()
print('Identical',count,'frames',pixels,'pixels')
targets(1920,1032,1.)
for i in range(90):
    p=dict(t=10.+i*.01,spread=(i/89.)**1.35*2319.,sheet=1,wash=.2)
    a=image(old,p);b=image(new,p)
    assert np.array_equal(a,b),i
    time.sleep(.012)
print('Identical 90-frame transition at native size')
for f in [dest,low]:f.color_attachments[0].release();f.release()
targets(1920,1032,1)
result={}
for key,sheet,moving in [('moving',1,True),('page',2,True),('cached',1,False)]:
    def measure(r,step):
        q=ctx.query(time=True)
        with q:
            for i in range(10):r.draw(7.+(step*10+i)*.008,sheet=sheet,moving=moving)
        ctx.finish()
        return q.elapsed/10000
    pairs=[]
    for i in range(29):
        if i%2:a=measure(old,i);b=measure(new,i)
        else:b=measure(new,i);a=measure(old,i)
        if i>=4:pairs.append([a,b])
        time.sleep(.012)
    result[key]=pairs
    a,b=[statistics.median(c) for c in zip(*pairs)]
    print(key,round(a,3),'->',round(b,3),'us',round(100*(1-b/a),2),'% saved, wins',sum(a>b for a,b in pairs))
print(ctx.error)
Path(sys.argv[2]).write_text(json.dumps(result))
