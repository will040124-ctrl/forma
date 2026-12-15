"""Build the three original 30-second MAD audition tracks.
python scripts/mad-studies.py artifacts/forma-mad-studies
Needs scipy, numpy and ffmpeg. This file and reel-score.py share one synth.
"""
from pathlib import Path
import importlib.util
import subprocess
import sys

import numpy as np
from scipy import signal

spec = importlib.util.spec_from_file_location("instrument", Path(__file__).with_name("reel-score.py"))
s = importlib.util.module_from_spec(spec)
spec.loader.exec_module(s)
s.mix = np.zeros((30 * s.SR, 2))
out = Path(sys.argv[1])
note, drum, air = s.note, s.drum, s.air


def publish(name, title, beat, lines, space, cover, rest=None):
    # Vocal timing follows the instrumental lead. Blank beats stay blank.
    doc = ['<tt xmlns="http://www.w3.org/ns/ttml" xml:lang="zh-Hans"><body dur="30s">']
    for part, first, text, offsets, stop in lines:
        assert len(text) == len(offsets)
        ts = [beat * (first + offset) for offset in [*offsets, stop]]
        assert ts[-1] <= 30 and all(a < b for a, b in zip(ts, ts[1:]))
        words = ''.join(f'<span begin="{a:.5f}s" end="{b:.5f}s">{c}</span>'
                        for a, b, c in zip(ts, ts[1:], text))
        doc.append(f'<div songPart="{part}"><p begin="{ts[0]:.5f}s" end="{ts[-1]:.5f}s">{words}</p></div>')
    (out / (name + ".ttml")).write_text('\n'.join([*doc, '</body></tt>']), encoding='utf8')
    s.save(name, 30, space, rest)
    # Small abstract sleeve made from two inks, for the album sampler only.
    a, b, c = cover
    art = (f"color=c=0x{a}:s=384x384:d=0.04,drawbox=x=0:y=250:w=384:h=134:c=0x{b}:t=fill,"
           f"drawbox=x=220:y=40:w=80:h=286:c=0x{c}:t=fill,drawbox=x=74:y=54:w=2:h=272:c=0x{c}:t=fill")
    subprocess.run(['ffmpeg','-v','error','-y','-i',str(out / (name + '.wav')),
                    '-f','lavfi','-i',art,'-map','0:a','-map','1:v',
                    '-c:a','flac','-c:v','png','-disposition:v','attached_pic',
                    '-metadata','title='+title,'-metadata','artist=Forma',
                    '-metadata','album=MAD · '+title,str(out / (name + '.flac'))],check=True)


def power(t0, key, duration, gain, pan):
    t = s.time(duration)
    x = 2*np.pi*440*2**((key-69)/12)*t
    a = x*(1+pan*0.003) + 0.06*np.sin(x*.05)
    # A palm-muted dyad, with two slightly different cabinets at the edges.
    q = np.tanh(2.6*(np.sin(a)+.54*np.sin(1.499*a)+.33*np.sin(2.003*a)))
    q *= np.exp(-t*1.88) * np.minimum(1,t*310)*np.minimum(1,(duration-t)*58)
    q = signal.sosfilt(signal.butter(2,[115,2700+pan*620],fs=s.SR,btype="bandpass",output="sos"),q)
    s.add(t0,gain*q,pan)


def ignition():
    d = 60/128
    roots = [38,38,34,36,38,41,34,36,38,34,41,36,38,34,36,38]
    for bar, k in enumerate(roots):
        t = bar*d*4
        if bar == 7:
            for i in range(5):
                drum(t+i*d*.5,'s',.08+i*.035, .2-i*.09)
            continue
        for j in (0,1.5,2,3.5) if bar not in [3,14,15] else (0,1,2):
            if bar == 15 and j > 0:
                continue
            dur = (1.4 if j in (0,2) else .41)*d
            if bar == 15:
                dur = 1.76
            for pan in (-.67,.67):
                power(t+j*d,k,dur,.088 if bar<4 else .13,pan)
            note(t+j*d,k-12,dur,.22,'bass')
            drum(t+j*d,'k',.45)
        for i in range(8 if bar != 15 else 1):
            if i in (2,6):
                drum(t+i*d/2,'s',.186,.07)
            drum(t+i*d/2,'o' if i in (0,7) else 'h',.045 if i%2==0 else .025,(-1)**i*.45)
        if bar != 15:
            for i, off in enumerate((0, .75, 1.5, 2, 3)):
                n = [0,7,12,14,7][(i+bar//2)%5]
                note(t+off*d,k+24+n,.46,.092 if bar<8 else .114,'wire',.35*(-1)**i)
        else:
            note(t,74,1.85,.19)
    air(6.45,1.3,.025)
    air(14.84,1.32,.037)
    publish('Ignition','逆燃',d,[
        ('Verse',0,'把火藏进纸里',[0,1,2,3,4,5.5],7.8),
        ('Verse',8,'让黑夜咬住我',[0,1,1.5,2,4,5],7.8),
        ('Pre-Chorus',16,'听见心跳',[0,1.5,3,4],7.8),
        ('Bridge',24,'停',[1.5],5.5),
        ('Chorus',32,'破开沉默',[0,1,2,3],7.9),
        ('Chorus',40,'撞成黎明',[0,1,2,4],7.75),
        ('Verse',48,'灰烬在倒飞',[0,1,2,3,4],7.8),
        ('Outro',56,'我还在燃烧',[0,1,2,3,4],8)
    ],.13,('e82c18','242132','fce9c4'),(14.43,14.974))


def satellite():
    d = .75
    for j,chord in enumerate([
            [38,57,64,69],[35,54,62,69],[31,55,62,71],[33,52,61,69],
            [35,54,62,73],[31,57,62,71],[38,57,64,69],[33,52,61,71],
            [31,55,62,69],[38,54,64,69]]):
        a = j*3.
        for i,k in enumerate(chord):
            note(a+.13*i,k,4.45,.15 if i==0 else .087,'bow',(-.25,.45,-.64,.71)[i])
        note(a,chord[0]+12,2.97,.13,'wire',-.25)
        for n,ix in enumerate((1,2,3,2)):
            if n==3 and j%3==1:
                continue
            key = chord[ix]+[12,0,12,12][n]
            note(a+n*d,key,2.76,.085 if n!=2 else .146,'bell',.3*(-1)**(n+j))
            if j in (4,5,7):
                note(a+(n+.5)*d,key+12,1.95,.032,'bell',.64)
        if j in (0,3,5,7,9):
            air(max(0,a-1.55),3,.018)
    s.mix[-48000:]*=np.linspace(1.,0.,48000)[:,None]
    publish('Satellite','月球背面',d,[
        ('Verse',0,'月亮忘了潮汐',[0,1,2.5,3,5,6],7.8),
        ('Verse',8,'我忘了引力',[0,1.5,2,4,5],7.9),
        ('Pre-Chorus',16,'向更深处漂去',[0,1,2,3.5,5,6],7.9),
        ('Chorus',24,'撞成黎明',[0,1,3,5],7.9),
        ('Outro',32,'落回你的眼睛',[0,1,2.5,3,4,6],8),
    ],.42,('2943ae','5dd7ed','090d34'))


def express():
    d = .375
    for j,k in enumerate([40,36,43,38,40,36,43,38,40,40,36,38,40,36,43,38,40,36,38,40]):
        at=j*1.5
        for i in range(4):
            t=at+i*d
            if j not in (7,19) or i==0:
                drum(t,'k',.37)
                drum(t+.5*d,'o',.047,.25)
                note(t+.44*d,k-12,.194,.245,'bass')
                note(t+.74*d,k,.093,.098,'wire',-.31)
            if j not in (7,19) and i%2:
                drum(t,'s',.128,-.12)
            if j==7 or (j==19 and i>0):
                continue
            for n in range(4):
                step = [0,12,7,14,12,7,19,12][(4*i+n+j//4)%8]
                note(t+n*d/4,k+12+step,.151,.053+.017*(n==2),'wire',.47*(-1)**n)
            if j in (4,5,6,8,9,10,11,14,15,16,17,18):
                top=[76,79,83,86,83,81,79,74][(j*4+i)%8]
                note(t,top,.369,.131,'saw',.12)
                note(t+.128,top,.36,.049,'bell',-.56)
        if j==19:
            note(at,64,1.48,.244,'bell')
            note(at,71,1.4,.142,'wire')
    for t in (5.19,10.6,17.2,23.2,28.3):
        air(t,1.15,.021)
    publish('Express','零点环线',d,[
        ('Verse',0,'末班车过站',[0,1,2,3,4],7.8),
        ('Verse',8,'霓虹在后退',[0,1,2,3,4.5],7.9),
        ('Pre-Chorus',16,'加速穿过夜色',[0,1,2,3,4,5],7.8),
        ('Bridge',24,'三二一',[0,1,2],6.7),
        ('Chorus',32,'沿着光的切线',[0,1,2,3,4,5],7.8),
        ('Chorus',40,'把城市折叠',[0,1,2,3,4],7.8),
        ('Verse',48,'再快一点',[0,1,2,3],7.9),
        ('Pre-Chorus',56,'飞出那道弯',[0,1,2,3,4],7.9),
        ('Chorus',64,'撞成黎明',[0,1,2,4],7.9),
        ('Outro',72,'终点是海',[0,1,2,4],8),
    ],.155,('104acd','fdd541','141325'))


if __name__ == '__main__':
    ignition()
    satellite()
    express()
