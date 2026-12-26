// 07 | Relief. All positions on the casting are millimetres, y points down.
// Pass 1 runs once. No projected detail or filtering changes with the light.
#include "scene.hlsl"
Texture2D<float4> substrate:register(t3);
Texture2D<float4> glyphs:register(t4);
Texture2D<float4> boughs:register(t5);
static const float2 span=float2(1777.77778,1000.);
float soft(float d,float r){return 1.-smoothstep(-r,r,d);}
float bar(float x,float r,float aa){return soft(abs(x)-r,aa);}
float box2(float2 p,float2 b){float2 d=abs(p)-b;return min(max(d.x,d.y),0.)+length(max(d,0.));}
float scar(float2 p,float2 a,float2 b){
    float2 r=p-a,s=b-a;
    return length(r-s*saturate(dot(r,s)/dot(s,s)));
}
// Untiled air pockets. Each support lies inside its cell, with an independent
// position, aspect ratio, size and occurrence threshold.
float pin(float2 p,float pitch,float probability,float wobble){
    float2 q=p/pitch;
    float2 id=floor(q);
    float x=hash(id+11.37),y=hash(id-3.41);
    float r=.039+.206*x*x;
    float2 c=.5+(float2(hash(id-17),hash(id+27))-.5)*(.96-2.35*r);
    float2 delta=frac(q)-c;
    delta.y*=.92+.65*y;
    return saturate((1.-length(delta)/r+wobble)*2.05)*smoothstep(1.-probability,1.09-probability,hash(id));
}
float fracture(float2 p,float width,float end,float seed,float aa){
    float along=p.y;
    float2 k=float2(seed,along*.008);
    float d=37.*cell(k)+12.*cell(k*2.81)+4.9*cell(k*6.05)+1.95*cell(k*17.4)+.97*cell(k*42.1);
    float r=width*sqrt(saturate(1.-along/end))*(.87+.36*cell(k*32.2));
    return saturate(soft(abs(p.x-d)-r,aa)*min(1.,r/aa))*smoothstep(-3.,10.,along);
}
float4 stonePS(Vertex v):SV_Target{
    float2 uv=v.uv,p=uv*span;
    float aa=520./resolution.y;
    float sand=hash(v.pos.xy+15.7)-.5;
    float mass=vapor(p*.0031+6.+weather.w,7,0);
    float wash=vapor(p*.0094+mass*.65,6,0.);
    float lime=vapor(p*.027+wash*.34,5,0.);
    float grain=cell(p*.43)+.43*cell(p*.85);
    float pebble=vapor(p*.126,4,0.);
    float chip=pebble*.62+grain*.29+.16*sand;
    // Slight irregularities along board joints, broken arrises, offset shutter boards.
    float2 q=p+float2(.012*(p.y-510.),-.019*(p.x-860.));
    float x=q.x-804.,y=q.y-767.;
    float side=q.x-1569.;
    float edge=abs(x)-.93+.36*cell(p*.052)+chip*.95;
    float bed=abs(y)-2.1+.69*cell(p*.06)+chip*2.4;
    float right=min(abs(side)-3.65,abs(side-53.)-3.)+chip*1.9;
    float outside=min(abs(q.x-99.)-1.9,abs(q.x-1704.)-1.65)+chip;
    float joint=min(min(edge,bed),min(right,outside));
    float crack=fracture(float2(p.x-322.-.33*(762.-p.y),762.-p.y),1.1,328.,17.,aa)
               +fracture(float2(p.x-374.+.47*(589.-p.y),589.-p.y),.56,147.,2.,aa)
               +fracture(float2(p.x-1174.-.33*p.y,p.y),1.24,295.,23.,aa)
               +fracture(float2(p.x-1177.+.47*(p.y-84.),p.y-84.),.73,112.,3.,aa)
               +fracture(float2(p.x-1340.+.42*(p.y-762.),p.y-762.),1.12,401.,5.,aa);
    float board=step(0.,x)+2.*step(0.,y);
    float2 g=p+board*117.+weather.w*13.71;
    float2 flow=g+float2(.19*grain+.42*lime,0.);
    float bleed=vapor(flow*float2(.056,.0023),5,0.);
    float wood=vapor(flow*float2(.31,.0042),3,0.);
    float streak=noise(flow*float2(.075,.0029));
    float drips=smoothstep(.6,.93,streak+mass*.14+lime*.12+pebble*.11);
    float patina=smoothstep(-.14,.46,-wash-mass*.84-lime*.51-bleed*.53-grain*.16);
    float efflorescence=smoothstep(.23,.6,lime+mass*.42+wash*.65+pebble*.44);
    float dirt=smoothstep(.32,.87,bleed+.83*mass+.57*wash+.42*lime+.3*grain);
    float spall=smoothstep(.36,.61,pebble*.62+.35*grain+.44*lime+.45*wash+.69*patina+
                .81*exp(-.054*abs(joint))-.62+.24*sand);
    float holes=max(pin(p,26.3,.076,.31*chip),pin(p+67.,13.8,.097,.29*chip));
    holes=max(holes,max(.84*pin(p+112.,7.94,.136,.25*chip),.55*pin(p-34.,3.43,.21,.13*chip)));
    float gaps=soft(joint,aa);
    float depth=soft(joint-1.5,1.9);
    float height=.41*mass+.35*wash+.21*lime+.08*pebble+.048*grain+.069*sand+.053*wood+
        .073*bleed-.27*spall-.77*holes-.14*patina-.33*crack-.87*depth-1.9*gaps;
    float value=.416+.061*mass+.063*wash+.049*lime+.038*pebble+.031*grain+.082*sand+
                .044*bleed+.028*wood-.083*drips-.088*patina+.078*efflorescence-.077*dirt;
    value*=1.+.062*step(0.,x)-.12*step(0.,y);
    float ao=(1.-.86*gaps)*(1.-.23*depth)*(1.-.69*holes)*(1.-.29*spall)*(1.-.76*saturate(crack));
    float oxide=.071*mass+.064*lime+.2*dirt-.12*efflorescence;
    // Cast-in form ties: socket, chamfer, inner plug, rust washed down from the lip.
    float2 tie=float2(q.x<807.?206.:1398.,q.y<482.?139.:673.);
    float2 bolt=q-tie;
    float r=length(bolt)+.57*chip+.3*grain;
    float mouth=soft(r-16.,.68+aa);
    float recess=soft(r-12.3,aa+.71);
    float plug=soft(r-6.1,aa);
    float rust=smoothstep(.38,.95,1.08-abs(bolt.x-.3*bleed)/22.-bolt.y/261.+.32*bleed+.19*grain+.21*lime)*
                 smoothstep(-14.,7.,bolt.y);
    oxide+=.69*rust+.66*plug;
    value*=1.-.32*rust;
    height-=1.8*mouth+2.65*recess-.64*plug;
    ao*=1.-.13*mouth-.56*recess-.15*plug-.20*bar(r-5.8,.81,aa);
    ao*=1.-.32*bar(r-19.3,.46,aa+.22);
    // Eroded maintenance stencil. Split bridges keep the centre of 0 attached.
    float2 z=q-float2(1382,304);
    float zero=abs(box2(z+float2(33,0),float2(18.,39.))-5.)-6.7;
    zero=max(zero,4.1-abs(z.y));
    float seven=min(box2(z-float2(34.,-43.),float2(28.,7.)),scar(z,float2(54,-33),float2(24,49))-7.7);
    seven=max(seven,abs(z.y)-50.);
    float st=soft(min(zero,seven)+chip*.83,aa);
    float stripe=soft(box2(z-float2(-1.,76.),float2(64.,3.4))+chip,aa);
    float paint=(.91*st+stripe)*smoothstep(-.17,.24,.13+wash+.41*lime+.29*grain+.43*pebble+.145*sand);
    value+=.46*paint;
    oxide+=stripe*paint*.85;
    height+=.10*paint;
    // The light well is separated by an exposed steel rebate.
    float steel=bar(side-26.5,26.3,aa);
    float rail=min(min(abs(side-9.),abs(side-14.)),min(abs(side-42.),abs(side-46.)));
    height+=steel*(-2.+.08*grain)-1.5*bar(rail,1.,aa);
    value=lerp(value,.17+.07*grain+.057*bleed+.18*wood,steel);
    ao*=1.-.7*bar(rail,1.,aa);
    return float4(height,max(.038,value),oxide,ao);
}

float tree(float2 uv,float occlusion,float t,float lod){
#ifdef FORMA_PLAYER
    lod=clamp(lod+log2(sceneOptics.x),0.,4.);
#endif
    float2 w=uv;
    float breeze=sin(t*.76)+.43*sin(t*1.25+.32)+.28*sin(t*2.6);
    float wind=.008*breeze+.007*sin(uv.x*10.+uv.y*5.+t*1.1);
    w+=float2(wind+.003*sin(uv.y*31.+t*2.4),.51*wind+.004*sin(uv.x*22.+t*2.1));
    w+=.0016*float2(sin(uv.y*79.+t*3.),sin(uv.x*52.+t*3.6));
    float2 d=exp2(lod)*float2(1./2048.,1./1152.)*.57;
    float alpha=boughs.SampleLevel(bilinear,w,lod).a*.32;
    alpha+=boughs.SampleLevel(bilinear,w+d,lod).a*.17;
    alpha+=boughs.SampleLevel(bilinear,w-d,lod).a*.17;
    alpha+=boughs.SampleLevel(bilinear,w+float2(-d.x,d.y),lod).a*.17;
    alpha+=boughs.SampleLevel(bilinear,w+float2(d.x,-d.y),lod).a*.17;
    float2 mask=smoothstep(.0,.095,min(w,1.-w));
    return saturate(alpha*1.11)*mask.x*mask.y*occlusion;
}
float windowAt(float t,float a,float b,float c,float d){
    return smoothstep(a,b,t)*(1.-smoothstep(c,d,t));
}
float motes(float2 uv,float t,float pitch,float seed){
    float2 p=uv*float2(1.77778,1.);
    p+=float2(.011*t+.02*sin(4.*p.y+t*.57),.014*t+.013*sin(p.x*6.+t*.95));
    p=p*pitch+seed;
    float2 id=floor(p);
    float k=hash(id);
    float2 center=.15+.7*float2(hash(id+6.),hash(id-11.));
    float2 d=frac(p)-center;
    float radius=.011+.021*k;
    return exp2(-dot(d,d)/(radius*radius))*smoothstep(.78,.99,k)*(.46+.39*sin(t*1.4+k*75.));
}
float3 film(float3 x){
    x=max(0.,x-.0038);
    return saturate((x*(2.1*x+.20))/(x*(2.08*x+1.52)+.113));
}
#include "projections.hlsli"
#ifdef FORMA_PLAYER
cbuffer Surface : register(b2){
    float4 bounds,clipRect,display; // pixel bounds, content mask, opacity/radius/local seconds
}
float2 wallUV(float2 uv,float4 camera){
    // Restrict the shot to the casting to avoid repeating borders on a pan.
    float zoom=clamp(camera.w+.018*(camera.z+1.),1.,1.16);
    float limit=(1.-1./zoom)*.5;
    float2 pan=clamp(float2(camera.x,1.5-camera.y)*.028,-limit,limit);
    return (uv-.5)/zoom+.5+pan;
}
#endif
float4 reliefPS(Vertex v):SV_Target{
    float2 u=v.uv,penUV=v.uv;
#ifdef FORMA_PLAYER
    u=wallUV(u,eyeLens);
    penUV=wallUV(penUV,inscriptionEye);
#endif
    float2 p=u*span;
    float2 dp=1./resolution,mm=dp*span;
    float t=time;
    float4 m=substrate.SampleLevel(bilinear,u,0);
    float2 dx=float2(dp.x,0),dy=float2(0,dp.y);
    float left=substrate.SampleLevel(bilinear,u-dx,0).x;
    float right=substrate.SampleLevel(bilinear,u+dx,0).x;
    float top=substrate.SampleLevel(bilinear,u-dy,0).x;
    float bottom=substrate.SampleLevel(bilinear,u+dy,0).x;
    float2 slope=float2(right-left,bottom-top)*.5/mm;
    float ao=m.a*(1.-.34*saturate((left+right+top+bottom-4.*m.x)*.57));
    float pigment=m.y;
    float3 stone=pigment*lerp(float3(.982,.977,.942),float3(1.19,.423,.15),m.z);
#ifdef FORMA_PLAYER
    // Keep the expensive pore field independent of the surface finish.
    float basalt=1.-step(.4,abs(sceneKind.y-1.));
    float copper=1.-step(.4,abs(sceneKind.y-2.));
    float ceramic=step(2.5,sceneKind.y);
    stone=lerp(stone,stone*float3(.26,.32,.39),basalt);
    stone=lerp(stone,lerp(float3(.59,.27,.12),float3(.102,.29,.26),
                        smoothstep(.36,.77,m.y+.28*m.z)),copper);
    stone=lerp(stone,float3(.78,.819,.802)*(.86+.26*m.y),ceramic);
    slope*=1.+.23*basalt-.47*copper-.74*ceramic;
#endif
    // Curve the cut down into the surface. Coverage is deliberately stored in
    // linear coordinates. Stroke edges are sampled in mm, not glyph atlas pixels.
    float2 loc=penUV+float2(m.y-.41,1.-m.a+.56*m.x)*float2(1.92,1.6)/span;
    float4 ink=glyphs.SampleLevel(bilinear,loc,0);
    float2 ix=float2(1.12/span.x,0),iy=float2(0,1.12/span.y);
    float4 cuts=float4(glyphs.SampleLevel(bilinear,loc-ix,0).r,glyphs.SampleLevel(bilinear,loc+ix,0).r,
                       glyphs.SampleLevel(bilinear,loc-iy,0).r,glyphs.SampleLevel(bilinear,loc+iy,0).r);
    float engraved=ink.r;
    float powder=ink.g;
    float interior=dot(cuts,.25);
    float bevel=0;
    float castLip=0;
    float rim=0;
    float strength=smoothstep(.15,.87,ao);
    float3 source=normalize(float3(starLift.xy,max(.08,starLift.z*.01)));
    [branch]if(engraved+interior>0.){
        float4 wide=float4(glyphs.SampleLevel(bilinear,loc-ix*2.2,0).r,glyphs.SampleLevel(bilinear,loc+ix*2.2,0).r,
                           glyphs.SampleLevel(bilinear,loc-iy*2.2,0).r,glyphs.SampleLevel(bilinear,loc+iy*2.2,0).r);
        float4 diagonal=float4(glyphs.SampleLevel(bilinear,loc-ix-iy,0).r,glyphs.SampleLevel(bilinear,loc+ix-iy,0).r,
                           glyphs.SampleLevel(bilinear,loc-ix+iy,0).r,glyphs.SampleLevel(bilinear,loc+ix+iy,0).r);
        float2 gradient=(cuts.yw-cuts.xz)*.62+(wide.yw-wide.xz)*.39+
                        (diagonal.ww-diagonal.xx+float2(1.,-1.)*(diagonal.y-diagonal.z))*.268;
        bevel=saturate(length(gradient));
        rim=max(0.,interior-engraved);
        slope-=gradient*strength*(1.1+pigment);
        // A grazing beam cannot reach the floor behind the near lip.
        float2 reach=(2.12*source.xy/max(.25,source.z))/span;
        float close=glyphs.SampleLevel(bilinear,loc+reach*.35,0).r;
        float farSide=glyphs.SampleLevel(bilinear,loc+reach,0).r;
        castLip=saturate(engraved-.61*close-.39*farSide)*strength;
        float chalk=powder*strength;
        stone=lerp(stone,float3(1.32,1.22,1.06)*(.52+1.16*pigment),chalk);
        stone+=float3(.36,.28,.21)*rim*strength;
        float deep=engraved*strength;
        ao*=1.-.28*deep-.29*bevel*deep;
        ao*=1.-.3*bevel*(1.-deep);
    }
    float3 n=normalize(float3(-slope,1.));
    float2 c=u-.5;
    float x=p.x+.012*(p.y-510.)-1596.;
    // Light from the stairwell sweeps under two broken shutters. One continuous
    // track, with no editing, time wrapping, resampled grain, or exposure cuts.
    float open=windowAt(t,-2.,6.8,16.7,21.5);
    float dusk=windowAt(t,22.8,29.8,33.7,39.9);
    float blue=windowAt(t,17.7,21.,23.9,28.);
    float fade=1.-.52*smoothstep(35.1,40.,t);
    float warm=smoothstep(5.,18.,t);
    float after=smoothstep(19.5,27.,t);
    // Cast to the true receiver. A positive surface displacement intercepts
    // the ray earlier. Deep seams and engraved floors move its footprint back.
    float relief=m.x-2.12*engraved*strength;
    float2 pos=(p-source.xy*(relief/max(.22,source.z)))*.001;
    float2 lightUV=pos*float2(.5625,1.);
    float band=lightUV.y-lightUV.x*(.64-.011*t)+.64-.057*t;
    float shutter=soft(abs(band)-(.075+.229*open),.025+.016*open);
    shutter*=1.-.94*bar(band-.154,.021,.011);
    shutter*=1.-.93*bar(band-.201,.005,.006);
    shutter+=.97*bar(band+.365,.012,.009);
    shutter+=.87*bar(band-.398,.027,.014);
    float opposite=lightUV.y+lightUV.x*.397-1.018+.0455*(t-29.);
    float slit=bar(opposite,.043+.189*dusk,.017);
    slit*=1.-.94*bar(opposite+.13,.021,.008);
    slit+=.97*bar(opposite-.286,.015,.011);
    float sun=shutter*open+slit*dusk;
    float2 proj=lightUV*.83+float2(.145-.013*t,.153-.013*t)+after*float2(.426,.225);
    float breezeTime=t;
#ifdef FORMA_PLAYER
    breezeTime=display.z;
#endif
    float gust=windowAt(t,8.73,10.64,10.88,14.)*inscription.y*min(1.,weather.y*1.54);
    proj+=gust*float2(.078+.022*sin(6.*u.y+2.*t),.012*sin(4.*u.x+3.1*t));
    float cast=tree(proj,.98,breezeTime*weather.y*1.51,2.25+1.07*smoothstep(.12,1.05,lightUV.x*.78+lightUV.y*.49)+.25*sin(t*.38+u.y*2.1));
    float shade=tree(u*.918+float2(.031,.015),.78,breezeTime*.61*weather.y,3.94);
    // The gust lifts the canopy out of the opening before the birds cross it.
    float clearing=gust*(1.-smoothstep(.33,.68,u.y));
    cast*=1.-.93*clearing;
    shade*=1.-.75*clearing;
    sun*=(1.-cast)*saturate(1.456-weather.x);
    float haze=open*exp(-3.5*abs(band))+dusk*exp(-4.8*abs(opposite));
    float3 sky=lerp(float3(.18,.28,.385),float3(.143,.212,.286),warm);
    sky+=float3(.049,.189,.315)*blue;
    sky*=fade*(1.37-.79*u.y)*(.98-.56*shade);
    sky+=float3(.28,.112,.045)*haze*(1.-.67*cast);
    float3 daylight=lerp(float3(2.82,1.95,1.15),float3(4.65,1.98,.66),warm);
    daylight=lerp(daylight,float3(5.73,1.54,.347),after);
    float dialAmount=inscription.x*windowAt(t,-2.3,1.82,5.88,8.8);
    float wind=inscription.y*windowAt(t,8.58,9.76,13.05,14.16);
    float transit=inscription.z*windowAt(t,19.86,21.58,25.87,26.85);
    float corona=inscription.w*windowAt(t,26.26,28.93,32.08,35.68);
    float3 projection=0.;
    float3 scattering=0.;
    [branch]if(dialAmount>0.){
        float glass;
        float obstruction=dial(pos,t,glass);
        float aperture=landing(pos,t);
        float incident=aperture*glass*(1.-.32*cast)*(1.-obstruction);
        float cloud=.72+.28*smoothstep(-.42,.2,cell(pos*1.14+float2(.084*t,.51)));
        sun=lerp(sun,incident*cloud*1.26,dialAmount);
        sky=lerp(sky,sky*float3(.44,.56,.72)+float3(.087,.034,.011)*aperture,dialAmount);
        daylight=lerp(daylight,float3(5.30,1.56,.34),dialAmount);
        haze=lerp(haze,.45*incident+.135*aperture,dialAmount);
    }
    [branch]if(wind>0.){
        float airborne=flight(pos,t)*wind;
        sun+=.26*clearing;
        sun*=1.-.88*airborne;
        haze*=1.-.48*airborne;
    }
    [branch]if(transit>0.){
        float shine;
        float3 train=platform(pos,t,shine);
        sun*=1.-.92*transit;
        sky=lerp(sky,sky*float3(.48,.51,.57),transit);
        projection+=train*transit*(1.-.44*cast);
        scattering+=train*transit*.024;
        sky+=float3(.26,.123,.062)*transit*shine;
    }
    [branch]if(corona>0.){
        float bloom,cover;
        float3 fire=occultation(pos,t,cast,bloom,cover);
        float darkness=corona*(.893+.107*cover);
        sun*=1.-.995*darkness;
        sky=lerp(sky,sky*float3(.62,.39,.33),darkness);
        haze*=1.-.95*darkness;
        projection+=fire*corona;
        scattering+=float3(.29,.064,.011)*bloom*corona;
    }
    // The electrical strip and the sun do not go out together. A second,
    // lower light from the opposite opening briefly casts a second canopy.
    // The moving edge is a function of position, never a screen-wide flash.
    float event=flags.x;
    float warning=event*windowAt(t,15.65,17.8,18.35,21.6);
    float cold=event*windowAt(t,19.4,21.8,24.7,27.6);
    float2 ray=lightUV;
    float front=t-1.14*(1.-ray.x)-.42*ray.y;
    float surge=event*windowAt(front,24.96,27.,27.65,29.68);
    float burn=event*windowAt(front,26.18,28.45,30.15,32.);
    float outage=event*smoothstep(28.45,30.87,front);
    float blackout=event*windowAt(front,29.85,31.7,32.72,35.);
    float wake=event*windowAt(front,32.07,34.91,36.4,40.1);
    float current=1.-event*smoothstep(25.18,27.33,t+.42*ray.y);
    float cloudFloor=cell(float2(ray.x*2.4+.13*t,ray.y*3.9+.24*t));
    float lower=ray.y+.34*ray.x+.053*cloudFloor;
    float column=ray.x-.175*ray.y;
    float skeleton=strip(column-.13,.038,.019)+strip(column-.765,.021,.014)
                 +strip(column-.729,.006,.011)+strip(lower-.78,.018,.016)
                 +strip(lower-.739,.004,.012);
    float frameShade=1.-saturate(skeleton);
    float2 branchRay=ray*float2(-.94,.94)+float2(1.012,-.032)
                     +float2(.032,-.024)*(t-27.);
    float emberCast=0.;
    [branch]if(surge+warning+wake>0.){
        float2 anchor=lerp(branchRay,ray*float2(-.83,.87)+float2(.94,.047),warning);
        emberCast=tree(anchor,.97,breezeTime*.68*weather.y,2.04+.9*ray.y);
    }
    float lowerBeam=strip(lower-1.14+.073*(t-16.),.13,.061);
    // The first warning catches the underside of the lintel. Existing
    // shadows and the new ones point in opposite directions.
    float scarlet=warning*(.19+.81*lowerBeam)*frameShade*(1.-emberCast);
    sun*=1.-.68*warning;
    daylight=lerp(daylight,float3(6.9,1.05,.185),warning);
    sky*=1.-warning*float3(.11,.57,.69);
    sky*=1.-cold*float3(.49,.36,.21);
    projection*=1.-cold*float3(.07,.43,.56);
    float heat=soft(.258+.12*cloudFloor+.035*sin(t*.75)-lower,.082);
    float backlight=surge*heat*frameShade*(1.-emberCast);
    float3 arc=lerp(float3(9.6,1.06,.117),float3(11.7,8.7,4.35),surge*surge);
    float3 secondary=arc*backlight+float3(4.93,.325,.048)*scarlet;
    float3 secondDir=normalize(float3(-.78,.39,.45));
    float hit=saturate(dot(n,secondDir));
    secondary*=(.16+.81*hit)*(1.-.39*castLip);
    sky+=surge*float3(.86,.46,.27)*(.24+.76*heat);
    // Once the white light passes, the station stays unpowered. Only
    // the underside of the far cloud bank can light the room again.
    float low=burn*(1.-outage)*(.13+.87*smoothstep(.52,1.23,lower));
    sky+=float3(1.14,.094,.017)*low;
    sun*=1.-outage;
    haze*=1.-outage;
    sky*=1.-outage*float3(.81,.71,.61);
    sky*=1.-.71*blackout;
    projection*=1.-.93*blackout;
    scattering*=1.-.87*blackout;
    float fractureY=ray.y+.348*ray.x-.58-.037*(t-34.);
    float crackBeam=strip(fractureY,.068+.087*wake,.043);
    crackBeam+=.68*strip(fractureY+.236,.012,.021)+.4*strip(fractureY-.224,.006,.012);
    float ember=wake*crackBeam*(1.-.91*cast)*frameShade;
    secondary+=float3(6.42,.534,.067)*ember*(.13+.95*saturate(dot(n,source)))*(1.-.65*castLip);
    sky+=float3(.32,.047,.012)*wake*exp(-3.25*abs(fractureY));
    scattering+=float3(.146,.018,.003)*ember;
    float atSlit=exp(-abs(x)*.0092);
    float slitPower=(.13+open*.76+dusk*.83+.12*blue)*fade*(1.-.77*corona)*current;
    float3 lamp=lerp(float3(1.,.375,.066),float3(.32,.77,1.),blue);
    float3 bounced=lamp*atSlit*(.27+.47*max(0.,n.x*sign(-x)))*slitPower;
    float a=saturate(dot(n,source));
    float self=1.;
    [unroll]for(int i=1;i<4;i++){
        float lengthMM=i*i*.72;
        float h=substrate.SampleLevel(bilinear,u+source.xy*(lengthMM/span),0).x;
        self*=1.-.63*smoothstep(.06,.68,h-m.x-lengthMM*source.z);
    }
    // Reflected skylight from the flooded lower level, rippling up the wall.
    [branch]if(blue>0.){
        float2 q=u*float2(10.2,17.);
        float2 wav=q+float2(.53*sin(q.y*.82+t*.91)+.22*cos(q.x*1.74-t),
                            .38*sin(q.x*1.44+t*1.06)+.39*cos(q.x*.77-t*.31));
        float rays=sin(wav.y+t*.68)+.64*cos(wav.y*1.82-t*.54+wav.x*.85)+.45*sin(wav.x*1.27+t*.6);
        float refract=.35*exp(-rays*rays*2.7)+.38*saturate(rays*.61+.35);
        float pool=smoothstep(.13,.92,u.y+.13*sin(q.x*.29+t*.9));
        sky+=blue*weather.z*(1.-.63*cold)*pool*refract*float3(.19,.47,.62)*(1.-.66*shade)*(.65+.44*n.y);
    }
#ifdef FORMA_PLAYER
    sky*=lerp(1.,sceneOptics.z,.38*blue);
#endif
    float3 ambient=sky*(.61+.32*n.z-.56*n.y+.13*n.x);
    float3 direct=daylight*sun*(a*.91+.083)*self*(1.-.89*castLip);
    float spec=pow(saturate(dot(n,normalize(source+float3(0,0,1)))),14.);
    direct+=projection*(.37+.84*a)*(.38+.62*self)*(1.-.75*castLip);
    float3 col=stone*(ambient+bounced+direct+secondary)*max(0.,ao);
#ifdef FORMA_PLAYER
    spec*=sceneOptics.y;
    float3 reflected=lerp(float3(1.,.54,.24),float3(.81,.96,1.),ceramic);
    col+=reflected*(copper+.66*ceramic)*spec*spec*(.2+.8*sun)*ao;
#endif
    col+=daylight*(.064+.081*bevel)*sun*spec*ao;
    // Skylight collects on the freshly exposed dust even in the shadow of the stair.
    col+=lerp(float3(.68,.62,.50),float3(.49,.616,.72),blue*.78)*powder*strength*(1.-.79*bevel)*(.39+.87*ao)*(.32+1.72*pigment)*(1.-.45*castLip);
    col+=bevel*strength*max(0.,dot(n,source))*float3(.273,.235,.18);
    float leak=bar(x,5.8,.9)*1.78+.46*bar(x,10.,1.6)+.56*exp(-abs(x)*.046);
    float shutters=.25+.75*bar(u.y-.42,.327,.019);
    col+=lamp*slitPower*shutters*(leak+.075*exp(-abs(x)*.006));
    float dust=motes(u,breezeTime,13.,23.)+.68*motes(u,breezeTime*.67,28.,83.);
#ifdef FORMA_PLAYER
    dust*=sceneOptics.w;
#endif
    col+=(.046*haze*(1.-.62*cast)+dust*(.1*haze+.27*sun))*daylight;
    col+=scattering*(.68+.84*dust)+projection*(.16*dust+.058*spec*ao);
    col+=dust*((surge*.36+backlight*.53)*float3(1.,.68,.37)
               +(burn*.33+ember*.87+wake*.17)*float3(1.5,.22,.046));
    col*=saturate(1.055-dot(c,c)*1.51);
    col*=grade.rgb*grade.w;
    col=film(col);
    // The lower source grazes the inscription. The lip keeps its glint,
    // but the floor of a deep cut stays dark against a bleached wall.
    float occluded=surge*smoothstep(.37,.76,col.g+.08*col.r);
    col*=1.-occluded*saturate(.81*engraved+.22*interior-.31*rim);
    col+=float3(.017,.023,.03);
    col=lerp(col,ink.rgb/max(.01,ink.a),saturate(ink.b*3.));
#ifdef FORMA_PLAYER
    col=lerp(col,sceneFog.rgb,sceneFog.a*(.38+.5*(1.-u.y))*(1.-engraved));
    if(sceneKind.z<.5) {
        col*=max(.0,1.+(sceneInk.a-1.)*engraved);
    } else if(sceneKind.z<1.5) {
        col=lerp(col,sceneInk.rgb*(.49+.6*col),saturate(engraved*sceneInk.a));
    } else {
        col+=sceneInk.rgb*(engraved+.15*interior)*sceneInk.a;
    }
#endif
    return float4(col,1);
}

#ifdef FORMA_PLAYER
float4 spacePS(Vertex v):SV_Target {
    float3 col=scene(v,true).rgb;
    float2 uv=v.uv;
    float haze=exp(-abs(uv.y-.594)*4.);
    col=lerp(col,sceneFog.rgb,sceneFog.a*(.4+.6*haze));
    float dust=motes(uv,display.z*weather.y,19.,weather.w);
    col+=dust*sceneOptics.w*float3(.83,.61,.43);
    // The glyph mask is independent of all lower-resolution lighting buffers.
    uv=wallUV(uv,inscriptionEye);
    float2 px=1./resolution;
    float4 letters=glyphs.SampleLevel(bilinear,uv,0);
    float a=letters.r;
    float glow=glyphs.SampleLevel(bilinear,uv-float2(px.x,0)*2.,0).r
              +glyphs.SampleLevel(bilinear,uv+float2(px.x,0)*2.,0).r
              +glyphs.SampleLevel(bilinear,uv-float2(0,px.y)*2.,0).r
              +glyphs.SampleLevel(bilinear,uv+float2(0,px.y)*2.,0).r;
    float halo=saturate(glow*.25);
    float shadow=glyphs.SampleLevel(bilinear,uv-px*1.75,0).r;
    col*=1.-saturate(.49*shadow+.25*halo);
    if(sceneKind.z>1.5)col+=sceneInk.rgb*.22*halo*sceneInk.a;
    col=lerp(col,sceneInk.rgb*saturate(.77+.28*letters.g),saturate(a*sceneInk.a));
    return float4(col,1);
}
Texture2D<float4> outgoingScene:register(t6);
Texture2D<float4> incomingScene:register(t7);

// The only pass that reads the position in GPUI's swap chain. The cached
// radiance and text therefore stay valid when chrome or window opacity changes.
float4 stageComposite(Vertex v):SV_Target {
    float3 col=outgoingScene.SampleLevel(bilinear,v.uv,0).rgb;
    float k=sceneMix.x;
    [branch] if(k>0.) {
        float3 right=incomingScene.SampleLevel(bilinear,v.uv,0).rgb;
        if(sceneMix.y>.5) {
            float across=(v.uv.x+.16*(1.-v.uv.y))/1.16;
            float radial=length((v.uv-.5)*bounds.zw)/(.5*length(bounds.zw));
            float d=sceneMix.y<1.5 ? across:radial;
            k=1.-smoothstep(k*1.24-.24,k*1.24,d);
        }
        col=sqrt(max(0.,lerp(col*col,right*right,k)));
    }
    float2 q=v.pos.xy-clipRect.xy;
    clip(min(q,clipRect.zw-q));
    float radius=min(display.y,.5*min(bounds.z,bounds.w));
    float2 corner=max(abs(v.pos.xy-bounds.xy-.5*bounds.zw)-.5*bounds.zw+radius,0.);
    float aMask=display.x;
    if(radius>0.5){
        float2 norm=corner/radius;
        aMask*=saturate(.5+radius*(1.-pow(dot(norm*norm,norm*norm),.25)));
    }
    return float4(col*aMask,aMask);
}
#endif
