"""Run from this folder with a built FormaScene.exe. Python 3, standard library."""
import copy
import json
from pathlib import Path
import subprocess
import tempfile
import wave

ROOT = Path(__file__).resolve().parent
EXE = ROOT / 'FormaScene.exe'
source = ROOT / 'themes' / 'afterglow.json'


def run(path, *args, fails=False):
    proc = subprocess.run([EXE, path, *map(str, args)], stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, timeout=30)
    assert bool(proc.returncode) == fails, (args, proc.returncode, proc.stderr)
    return proc.stdout


def test_data():
    sample = json.loads(source.read_text(encoding='utf8'))
    for path in (ROOT / 'themes').glob('*.json'):
        run(path, 'check')
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder) / '主题草稿.json'
        def verify(change, fails=True):
            scene = copy.deepcopy(sample)
            change(scene)
            path.write_text(json.dumps(scene, ensure_ascii=False), encoding='utf-8-sig')
            run(path, 'check', fails=fails)
        verify(lambda x: x.update(version=2))
        verify(lambda x: x.update(sequence=[]))
        verify(lambda x: x.update(sequence=[dict(at=1, place="unknown")]))
        if 'sequence' in sample:
            verify(lambda x: x['sequence'][1].update(at=0))
            verify(lambda x: x['sequence'][3].update(place='random'))
            verify(lambda x: x['sequence'][3].update(lens=-1))
            verify(lambda x: x['sequence'][3].update(look=x['sequence'][3]['from']))
            verify(lambda x: x.pop('sequence'),fails=False)
        verify(lambda x: x.update(script='unrecognized'))
        verify(lambda x: x.update(keys=[]))
        verify(lambda x: x['keys'][1].update(at=0))
        verify(lambda x: x['keys'][1].update(eye=[1, -1, 1]))
        verify(lambda x: x['lyrics'][0].update(end=14))
        verify(lambda x: x['lyrics'][0].update(area=[.7, 0, .8, .3]))
        verify(lambda x: x['blocks'][0].update(material='custom'))
        verify(lambda x: x['blocks'][0].update(max=x['blocks'][0]['min']))
        verify(lambda x: x.update(blocks=x['blocks']*3))
        def simple(x):
            x.pop('sequence',None)
            x.update(blocks=[], lyrics=[], name='晨光', performance='standard')
        verify(simple, fails=False)
        verify(lambda x: x.update(performance="future"))
        verify(lambda x: x.update(performance="relief"))  # relief rejects the city sequence
        verify(lambda x: x.update(performance="standard"))
        verify(lambda x: x['keys'][-1].update(at=38))
        verify(lambda x: x['lyrics'][0]['stamps'].pop())
        verify(lambda x: x['lyrics'][0]['stamps'].__setitem__(1, 3.2))
        verify(lambda x: x['lyrics'][0]['stamps'].__setitem__(-1, 6.2))
        verify(lambda x: x['lyrics'][0].update(text="没有字稿验证"))
        verify(lambda x: x['lyrics'].pop())
        verify(lambda x: x.update(rig="none"))
        path.write_text('{',encoding='utf8')
        run(path,'check',fails=True)
    print('All valid and invalid JSON cases passed')


def test_score():
    p = ROOT / 'audio' / 'FaultLine.wav'
    if p.is_file():
        with wave.open(str(p),'rb') as sound:
            assert (sound.getframerate(),sound.getnchannels(),sound.getsampwidth(),sound.getnframes())==(48000,2,2,1920000)
        print('Score OK: stereo, 48 kHz, 40 s (no output device opened)')


def test_projections():
    # Isolate each cue from other lighting and confirm the old wall can still play.
    wall=ROOT/'themes'/'wall.json'
    score=json.loads(wall.read_text(encoding='utf8'))
    score.pop('projections',None)
    with tempfile.TemporaryDirectory() as folder:
        route=Path(folder)/'wall.json'
        def select(**values):
            obj=dict(score,projections=values) if values else score
            route.write_text(json.dumps(obj),encoding='utf8')
        def image(at):
            return run(route,'cached',640,360,1,round(at*60),'-')[1::4]
        def compare(a,b):
            return sum(abs(x-y)>8 for x,y in zip(a,b))
        for name,at in [('clock',4.4),('flock',11.6),('train',24.2),('eclipse',31.3)]:
            select()
            old=image(at)
            select(**{name:1})
            count=compare(old,image(at))
            assert count>260,(name,count)
            assert image(15.6)==run(wall,'cached',640,360,1,936,'-')[1::4]
            print(name, count, 'changed pixels at',at,flush=True)
        # On the open landing the centre spindle must block the sun. Two
        # samples on the same concrete, next to the hub, still see the sky.
        select(clock=1)
        clock=image(4.4)
        def level(x,y,r=3):
            return sum(clock[640*j+i] for j in range(y-r,y+r+1)
                       for i in range(x-r,x+r+1))/(2*r+1)**2
        hub=level(360,172)
        clear=(level(330,173)+level(383,173))*.5
        assert clear-hub>38, ('clock penumbra',hub,clear)
        # The last surge throws the distant canopy in relief. Power fails
        # after the surge and the narrow return never fills the wall again.
        select(extinction=1)
        def mean(at):
            pixels=image(at)
            return sum(pixels)/len(pixels)
        surge, dark, last=mean(28.1),mean(31.25),mean(37.5)
        print("extinction",surge,dark,last,flush=True)
        assert surge>2.2*dark and dark<last<.74*surge
        select(extinction=1.5)
        run(route,'check',fails=True)
        select(train=1.1)
        run(route,'check',fails=True)
        select(unknown=1)
        run(route,'check',fails=True)
        select(clock=0,flock=0,train=0,eclipse=0)
        zero=image(4.4)
        select()
        assert zero==image(4.4)

def test_renderer():
    for path in sorted((ROOT / 'themes').glob('*.json')):
        run(path, 'smoke', 960, 540)
        w,h=640,360
        def frames(mode, start, number=1):
            pixels=run(path,mode,w,h,number,start,'-')
            assert len(pixels)==4*w*h*number
            return pixels
        # A non-keyframe time, crossing the 4-frame illumination boundary.
        seq=frames('cached',201,6)
        last=frames('cached',206)
        assert last==seq[-len(last):] and seq[:len(last)]!=last
        assert last==frames('cached',206)
        # In DOOM, the opening wall hides the sky. Measure the scene after the wipe.
        skyframe=939 if path==source else 206
        reference=frames('reference',skyframe)
        sky=frames('cached',skyframe)
        diff=[abs(a-b) for i,(a,b) in enumerate(zip(sky,reference)) if i%4!=3]
        mean=sum(diff)/len(diff)
        assert mean<1., mean
        titles=frames('titles',206)
        assert titles!=last
        result=frames('titles',201,6)
        assert result[-len(last):]==titles
        if path.stem=='wall':
            score=json.loads(path.read_text(encoding='utf8'))['lyrics']
            def footprint(line, at, threshold):
                x,y,b,d=line['area']
                px=frames('titles',at)[1::4]
                base=frames('cached',at)[1::4]
                return {j*w+i for j in range(int(y*h),int((y+d)*h))
                        for i in range(int(x*w),int((x+b)*w))
                        if abs(px[j*w+i]-base[j*w+i])>threshold}
            seen=[]
            for i,phrase in enumerate(score):
                at=round((phrase['end']-.22)*60)
                points=footprint(phrase,at,16)
                assert len(points)>380,(phrase['text'],len(points))
                seen.append(points)
                if i in (8,9):
                    prev=seen[i-5]
                    assert len(points & prev)>.70*min(len(prev),len(points)),i
                    assert frames('titles',at-9,10)[-4*w*h:]==frames('titles',at)
            assert len(footprint(score[0],461,3))>120,'cut disappeared during the next line'
            # "一瞬间" loses its powder at 28.6 s. Its cut remains until 31.7.
            assert len(footprint(score[7],1822,3))>120
            for f in (0,1910,2400):
                assert frames('titles',f)==frames('cached',f),f
            print('Relief: all ten inscriptions, residual cut, repeated footprint and seeks OK')
        if path == source:
            # Check the real glyph coverage even during the exposed hold of each line.
            data = json.loads(source.read_text(encoding='utf8'))
            for line in data['lyrics']:
                frame = round((line['end']-.22)*60)
                ink = frames('titles',frame)
                wall = frames('cached',frame)
                count = sum(abs(x-y)>22 for x,y in zip(ink[1::4],wall[1::4]))
                assert count>225, (line['text'],count)
            # Inspect stroke growth, the reprise, and identical results after seeking.
            for frame in [343, 545, 591, 714, 773, 927, 1057, 1154, 1286, 1452, 1551, 1700, 2049, 2259]:
                a=frames('titles',frame)
                assert a!=frames('cached',frame),frame
                seq=frames('titles',frame-6,7)
                assert seq[-len(a):]==a, frame
                assert seq[:len(a)]!=a
            assert frames('titles',1822)==frames('cached',1822)
            print('DOOM wall, chorus, moving camera, reprise, last wall and empty interval OK')
        print(f'{path.stem}: controls, reload, switch, seek, caption OK. RGB mean error {mean:.5f}/255')


if __name__=='__main__':
    test_data()
    test_score()
    test_projections()
    test_renderer()
