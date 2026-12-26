"""D3D regression. Run against an unpacked kit. Requires NumPy only for frame statistics."""
from pathlib import Path
import json,sys,tempfile,subprocess as sp
import numpy as np
root=Path(sys.argv[1]).resolve() if len(sys.argv)>1 else Path(__file__).resolve().parent
exe=root/'FormaScene.exe'
wall='--wall' in sys.argv
scene=root/'themes'/('wall.json' if wall else 'afterglow.json')
data=json.loads(scene.read_text('utf8'))

def capture(path,frame,count,mode='cached',size=(640,360)):
    w,h=size
    p=sp.Popen([exe,path,mode,str(w),str(h),str(count),str(frame),'-'],stdout=sp.PIPE)
    try:
        for i in range(count):
            b=p.stdout.read(w*h*4)
            assert len(b)==w*h*4
            yield np.frombuffer(b,np.uint8).reshape(h,w,4)
    finally:
        p.stdout.close()
        assert p.wait()==0

def measure(path,start,n,label,mode='cached',size=(640,360)):
    prev=delta=None
    results=[]
    for index,a in enumerate(capture(path,start,n,mode,size)):
        # All three channels contribute. Test high contrast, one-frame reversals separately from motion.
        s=a[:,:,1].astype(np.int16)*2+a[:,:,2]+a[:,:,0]
        if prev is not None:
            d=s-prev
            if delta is not None:
                reversal=np.minimum(abs(delta),abs(d))*(np.sign(delta)*np.sign(d)<0)
                results.append((start+index-1,reversal.max()/4,reversal.mean()/4,
                                (reversal>128).sum(), (reversal>256).sum(), abs(d.mean())/4))
            delta=d
        prev=s
    r=np.array(results)
    print(label, 'peak',r[:,1].max(),'mean',round(r[:,2].mean(),6),'over32',int(r[:,3].sum()),
          'over64',int(r[:,4].sum()),'largest step',round(r[:,5].max(),4),
          'worst frame',int(r[r[:,2].argmax(),0]),flush=True)
    return r

def test():
    with tempfile.TemporaryDirectory() as d:
        path=Path(d)/'stable.json'
        # Read the same instant repeatedly, including cache changes at EOF.
        freeze=list(capture(scene,2400,12))
        print('EOF repeats',sum(not np.array_equal(freeze[0],b) for b in freeze[1:]))
        assert all(np.array_equal(freeze[0],b) for b in freeze)
        if wall:
            # Clock, gust, quiet hold, train, totality and return of the light.
            for start in (216,636,858,1229,1398,1815,2057):
                a=measure(scene,start,100,'wall at '+str(start))
                assert a[:,3].sum()==0 and a[:,5].max()<3
            if '--full' in sys.argv:
                a=measure(scene,0,2401,'full wall 1080p',size=(1920,1080))
                assert a[:,3].sum()==0 and a[:,5].max()<3
            return
        # Controlled slow camera at constant height and exposure.
        ctrl=json.loads(scene.read_text(encoding='utf8'))
        ctrl.pop('sequence',None)
        ctrl.update(lyrics=[],performance='standard',wind=0)
        k=dict(ctrl['keys'][1],at=0,eye=[-.43,1.32,-4.25],ease='linear')
        ctrl.update(keys=[k,dict(k,at=2,eye=[-.43,1.32,-4.25])])
        path.write_text(json.dumps(ctrl),encoding='utf8')
        a=measure(path,0,120,'still')
        ctrl['keys'][1]['eye'][0]=.08
        path.write_text(json.dumps(ctrl),encoding='utf8')
        b=measure(path,0,120,'dolly')
        c=measure(scene,423,110,'courtyard')
        e=measure(scene,359,61,'near wall')
        print('shots',len(data.get('sequence',[])),flush=True)
        assert a[:,4].sum()==0
        assert b[:,3].sum()==0,'high contrast one-frame pulses on slow motion'
        assert e[:,2].mean()<.1,'textured wall shimmer'
        assert len(data.get('sequence',[]))>=6,'single architecture'
        assert c[:,3].sum()==0 and e[:,3].sum()==0
    if '--full' in sys.argv:
        full=measure(scene,0,2400,'full 1080p background',size=(1920,1080))
        assert full[:,3].sum()==0
        assert full[:,5].max()<3,'exposure discontinuity'
if __name__=='__main__': test()
