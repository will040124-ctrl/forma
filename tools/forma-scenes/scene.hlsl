// The courtyard is generated from geometry and noise, without external maps.
// The two optional textures hold only the previous and next computed sky radiance.
cbuffer Frame : register(b0) {
    float2 resolution; float time, blend;
    float4 eyeLens, starLift, grade, weather, flags, inscription;
}
#ifdef FORMA_PLAYER
cbuffer OpticalFrame : register(b3) {
    float4 sceneFog, sceneOptics, sceneInk, sceneKind, sceneMix, inscriptionEye;
}
#endif
struct Solid { float4 low, high; };
cbuffer Layout : register(b1) { Solid solids[64]; };
Texture2D<float4> previousSky : register(t0);
Texture2D<float4> nextSky : register(t1);
Texture2D<float4> waterView : register(t2);
SamplerState bilinear : register(s0);
struct Vertex {float4 pos:SV_Position;float2 uv:TEXCOORD0;};
Vertex vertex(uint id:SV_VertexID) {
    Vertex v;
    v.uv=float2((id<<1)&2,id&2);
    v.pos=float4(v.uv*float2(2,-2)+float2(-1,1),0,1);
    return v;
}
float hash(float2 p){
    float3 p3=frac(p.xyx*float3(.1031,.1030,.0973));
    p3+=dot(p3,p3.yzx+33.33);
    return frac((p3.x+p3.y)*p3.z);
}
float noise(float2 p){
    float2 q=floor(p), f=frac(p); f=f*f*(3-2*f);
    return lerp(lerp(hash(q),hash(q+float2(1,0)),f.x),lerp(hash(q+float2(0,1)),hash(q+1),f.x),f.y);
}
float fbm(float2 p) {
    float s=0., a=.52;
    [unroll] for(int i=0;i<5;i++) {
        s+=noise(p)*a;
        p=mul(float2x2(1.83,1.06,-1.06,1.83),p)+7.7; a*=.49;
    }
    return s;
}
static const float3 amber=float3(1,.315,.085);
static const float3 cool=float3(.16,.225,.28);
float2 solar(float t){return starLift.xy;}
// Smooth triangular gradient noise. No axis-aligned value interpolation in cloud detail.
float2 grad(float2 lattice) {
    float2 v=float2(hash(lattice),hash(lattice+float2(51.9,14.5)))*2.-1.;
    return v*rsqrt(max(.016,dot(v,v)));
}
float cell(float2 p) {
    float2 tile=floor(p+.3660254*(p.x+p.y));
    float2 d=p-tile+.211324865*(tile.x+tile.y);
    float2 side=(d.x>d.y)?float2(1,0):float2(0,1);
    float2 e=d-side+.211324865;
    float2 f=d-.57735027;
    float3 a=max(.5-float3(dot(d,d),dot(e,e),dot(f,f)),0.);
    a*=a;
    return 90.*dot(a*a,float3(dot(d,grad(tile)),dot(e,grad(tile+side)),dot(f,grad(tile+1.))));
}
float vapor(float2 p, int layers, float footprint) {
    float v=0., a=.49;
    [loop] for(int i=0;i<layers;i++){
        v+=a*cell(p)*(1.-smoothstep(.26,.66,footprint));
        p=mul(float2x2(1.48,1.26,-1.26,1.48),p)+float2(3.6,1.3);
        a*=.535; footprint*=1.945;
    }
    return v;
}
// Cache only broad changes of sky irradiance. Native pixels reconstruct the cloud edges.
float3 skyField(float2 dir, float t) {
    float r=length(dir-solar(t));
    t*=weather.y;
    float2 a=dir*float2(1.42,2.4)+float2(-.013*t,4.9)+weather.ww;
    float w=vapor(a,4,.008);
    float upper=vapor(a+float2(6.,2.7)+w*.21,4,.008);
    float lower=vapor(a*1.5+float2(-.009*t,.33),3,.012);
    float thickness=smoothstep(-.43,.52,.61*upper+.48*lower+.58*w+dir.y*.39);
    float sunset=exp(-max(0.,dir.y-.066)*4.5);
    float3 base=lerp(float3(.067,.098,.131),float3(.76,.248,.075),sunset);
    base+=float3(1.23,.407,.096)*exp(-r*7.8);
    float3 shade=lerp(cool*.14,float3(.376,.146,.064),sunset);
#ifdef FORMA_PLAYER
    thickness=saturate(thickness*(.42+weather.x*1.25));
#endif
    return lerp(base,shade,thickness*.78);
}
float4 light(Vertex v):SV_Target {
    return float4(skyField((v.uv-.5)*float2(2.8,1.6),time),1);
}
float3 radiance(float2 ray,bool useCache) {
    if(!useCache) return skyField(ray,time);
    float2 uv=ray/float2(2.8,1.6)+.5;
    return lerp(previousSky.SampleLevel(bilinear,uv,0).rgb,
                nextSky.SampleLevel(bilinear,uv,0).rgb,blend);
}
float cityHeight(float x,int i,out float seed,out float xCell,out float roof) {
    float z=(x+2.173*i)*(84.-i*17.);
    float id=floor(z);
    seed=hash(float2(id,6+i)); xCell=frac(z);
    float cluster=smoothstep(.28,.74,noise(float2(x*8.,i*6.4)));
    float topper=hash(float2(44.,id));
    float height=.008+.066*cluster+.012*seed+.072*seed*seed*seed;
    height*=.80-.109*i;
    float blockWidth=.28+topper*.19;
    roof=height*(.66+.34*step(abs(xCell-.5),blockWidth));
    roof+=.006*step(abs(xCell-.55),blockWidth*.64);
    roof+=.004*step(abs(xCell-.51),blockWidth*.36);
    return roof+.024*step(.76,topper)*step(abs(xCell-.51),.028);
}
float3 horizon(float2 ray, float3 env,float aa) {
    float2 sun=solar(time);
    float r=length(ray-sun);
    float disk=1-smoothstep(.032-aa*1.7,.032+aa*1.7,r);
    float windTime=time*weather.y;
    float2 wind=ray*float2(3.9,7.5)+float2(-windTime*.018,2.87)+weather.ww;
    float2 driftField=float2(vapor(wind,4,aa*6.),vapor(wind*.8+12.37,4,aa*5.));
    float2 shape=wind+.31*driftField;
    float body=vapor(shape,7,aa*7.);
    float erosion=vapor(2.24*shape+float2(.013*windTime,3.4)-.32*driftField,6,aa*16.);
    float wisp=vapor(ray*float2(8.1,19.)+float2(-windTime*.049,1.)+.21*driftField,6,aa*17.);
    float water=.45*body+.29*erosion+.47*wisp+.15*driftField.y;
    float density=smoothstep(-.195,.295,water+weather.x-.5+.54*(ray.y-.137));
    float trans=exp2(-4.2*density);
    float backLight=exp(-r*6.);
    float3 shade=lerp(cool*.13,float3(.198,.069,.029),exp(-max(ray.y-.067,0.)*8.));
    float3 c=lerp(shade,env,trans);
    c+=float3(7.,3.52,1.58)*disk*trans;
    c+=float3(1.66,.595,.176)*exp(-abs(.032-r)*34.)*(.105+.95*trans);
    c+=float3(.71,.32,.13)*backLight*(.1+trans*.24+pow(1.-abs(.52-density),4.)*.35);
    float3 haze=float3(.48,.23,.124)*(.54+.81*exp(-abs(ray.x-sun.x)*4.3));
    float hills=.078*fbm(float2(ray.x*5.,32.5))+.018;
    c=lerp(c,haze,1.-smoothstep(hills-aa,hills+aa,ray.y));
    [branch] if(flags.y>.5) {
        [unroll] for (int k=0;k<3;k++) {
            float altitude=.066+.107*vapor(float2(ray.x*2.4,12.5+k*1.9),7,aa*2.)-.025*k;
            float3 mountains=lerp(haze*.41,float3(.027,.034,.039),k*.41);
            mountains+=.025*vapor(ray*float2(11.,5.),4,aa*10.);
            c=lerp(c,mountains,1-smoothstep(altitude-aa,altitude+aa,ray.y));
        }
        c+=float3(.058,.023,.006)*exp(-abs(ray.y)*12.);
    } else {
        // The sky brightens the dusty air below roof level, especially behind the near city.
        [unroll] for(int i=0;i<4;i++) {
            float seed,x,roof;
            float height=cityHeight(ray.x,i,seed,x,roof);
            float falloff=exp(-max(0.,ray.y+.024)*17.);
            float rank=i*.33333;
            float sunward=exp(-abs(ray.x-sun.x)*4.);
            float plume=fbm(ray*float2(12.,27.)+float2(13.*i-.032*windTime,33.+i));
            float visibility=saturate(.24+.68*rank+.22*seed-.31*falloff-.27*plume);
            float3 city=lerp(haze,float3(.024,.027,.036),visibility);
            city*=.84+.13*step(.34,x)+.13*seed;
            float slots=step(.56,frac(ray.y*(450.-i*58.)))*step(.52,frac(x*8.));
            city*=1.-.09*slots;
            float lit=step(.973,hash(float2(floor(x*5.)+seed,floor(ray.y*228.))));
            city+=.038*rank*lit*slots*float3(.99,.76,.51);
            city+=amber*(.04+.11*plume)*sunward;
            c=lerp(c,city,1-smoothstep(height-aa,height+aa,ray.y));
        }
        // Near industrial monoliths, one stepped communications tower and an elevated span.
        float x=ray.x;
        float mass=abs(x-.588);
        float height=.060+.123*step(mass,.027)+.026*step(mass,.019)+.017*step(mass,.013);
        height+=.049*step(abs(x-.579),.0014);
        float shaft=smoothstep(.0016,.0004,abs(x-.579))*step(.19,ray.y);
        float rib=.91+.075*step(.25,frac(x*186.))-.075*step(.86,frac(ray.y*118.));
        float3 tower=lerp(float3(.054,.048,.049),float3(.196,.126,.081),step(x,.571))*rib;
        tower*=.86+.11*step(.21,frac(x*440.))+.08*noise(float2(x*95.,ray.y*168.));
        float span=step(abs(ray.y-.101+.023*x),.0036)*step(.465,x)*step(x,.72);
        span+=step(abs(frac(x*21.3)-.5),.028)*step(.462,x)*step(ray.y,.101-.023*x);
        float smoke=.5+.56*vapor(ray*float2(6.,12.)+float2(-windTime*.045,0),5,aa*11.);
        tower=lerp(tower,haze,.16+.58*smoothstep(.175,.025,ray.y)*smoke);
        c=lerp(c,tower,saturate(span+step(mass,.027)*(1.-smoothstep(height-aa,height+aa,ray.y))));
        c+=float3(.69,.026,.003)*shaft*step(.271,ray.y)*step(ray.y,.277);
        float drift=.5+.49*vapor(ray*float2(8.,13.)+float2(-windTime*.038,smoke*.43)+.35*driftField,6,aa*15.);
        float mist=smoothstep(.22,.76,drift+smoke*.12)*smoothstep(.132,.025,ray.y);
        c=lerp(c,haze*1.08,.46*mist);
        c+=float3(.27,.108,.026)*exp(-r*8.)*(1.-.5*density);
        c+=float3(.03,.021,.009)*smoke;
    }
    return c;
}
struct Hit { float t; float3 n; float tag; float lift; };
// Straight cuts and orthogonal architecture allow analytic visibility and a single exact hit.
void block(inout Hit hit, float3 ro,float3 inv,float3 lo,float3 hi,float tag) {
    float3 a=(lo-ro)*inv, b=(hi-ro)*inv;
    float3 low=min(a,b), high=max(a,b);
    float t=max(low.x,max(low.y,low.z));
    if(t>0 && t<hit.t && t<min(high.x,min(high.y,high.z))){
        hit.t=t; hit.tag=tag;
        hit.n=-sign(inv)*step(t,low);
    }
}
float heightGate(float t) {return starLift.z;}
Hit world(float3 ro,float3 rd) {
    float3 inv=sign(rd+1e-8)/max(abs(rd),1e-7);
    Hit h;h.t=1e5;h.tag=0.;h.n=0.;h.lift=0.;
    float base=heightGate(time);
    [loop] for(int j=0;j<int(flags.x);j++) {
        Solid s=solids[j];float3 lift=float3(0,base*s.high.w,0);
        float old=h.t;
        block(h,ro,inv,s.low.xyz+lift,s.high.xyz+lift,s.low.w);
        if(h.t<old) h.lift=lift.y;
    }
    return h;
}
#ifdef FORMA_PLAYER
// Finite-source shadow on a receiver. Interval overlap fades near the
// silhouette in proportion to the distance travelled to the occluder.
// No frame jitter or temporally accumulating depth maps.
float visibilityToSky(float3 p, float3 sun, float footprint) {
    float visibility=1.;
    float3 inv=sign(sun+1e-7)/max(abs(sun),.00001);
    [loop] for(int i=0;i<int(flags.x);++i) {
        Solid b=solids[i];
        float3 raise=float3(0,starLift.z*b.high.w,0);
        float3 a=(b.low.xyz+raise-p)*inv;
        float3 c=(b.high.xyz+raise-p)*inv;
        float3 lo=min(a,c),hi=max(a,c);
        float entry=max(lo.x,max(lo.y,lo.z));
        float exitT=min(hi.x,min(hi.y,hi.z));
        float penumbra=max(.002,footprint)+max(entry,0.)*.019*sceneOptics.x;
        float covered=smoothstep(-penumbra,penumbra,exitT-max(.001,entry));
        visibility=min(visibility,1.-covered*smoothstep(0.,.009,entry));
    }
    return visibility;
}
#endif
float joint(float v,float width,float pixelSize) {
    return 1.-smoothstep(width-pixelSize,width+pixelSize,abs(v));
}
// Analytic texture footprint, including the increase at grazing angles.
// Sampling derivatives inside divergent hit branches is unreliable at silhouettes.
float filterNoise(float2 uv, float frequency,float width){
    return .5+(noise(uv*frequency)-.5)*(1.-smoothstep(.18,.74,width*frequency));
}
float filterFbm(float2 uv, float width){
    float sum=0.,a=.52;
    [unroll] for(int i=0;i<5;i++){
        sum+=a*filterNoise(uv,1.,width);
        uv=mul(float2x2(1.83,1.06,-1.06,1.83),uv)+7.7;
        width*=2.12; a*=.49;
    }
    return sum;
}
float3 wall(float3 p,Hit h,float2 sun,float aa,float viewCos){
    float floorSlab=abs(h.n.y);
    float2 uv=floorSlab>.5?p.xz:(abs(h.n.x)>.5?p.zy:p.xy);
    if(floorSlab<.5) uv.y-=h.lift;
    uv+=float2(h.n.x*3.71-h.n.z*1.56,0);
    float px=aa*h.t/max(.06,viewCos);
    float chip=filterNoise(uv,43.,px)*.7+filterNoise(uv,129.,px)*.3;
    float2 panel=float2(2.4,1.2);
    float2 q=uv/panel;
    float tint=hash(floor(q));
    float2 gap=abs(frac(q+.5)-.5)*panel;
    float seam=joint(min(gap.x,gap.y),.002+chip*.008,px)*min(1.,.009/px);
    float seamEdge=joint(min(gap.x,gap.y)-.01,.004,px)*smoothstep(.44,.62,chip)*min(1.,.005/px);
    float2 hole=(frac(q*float2(3,2))-.5)*float2(.8,.6);
    float d=length(hole);
    float bore=joint(d,.018+.006*chip,px)*min(1.,.021/px)*(.7+.3*noise(floor(q*float2(3,2))));
    float rim=joint(d-.026,.004,px)*min(1.,.006/px)*saturate(hole.y*40.);
    float rough=filterNoise(uv,6.,px)+.5*filterNoise(uv,25.,px)+.39*filterNoise(uv,74.,px);
    float run=filterNoise(uv*float2(1.,.051),11.,px)*.4+filterNoise(uv*float2(1.,.031),45.,px)*.36;
    float pores=smoothstep(.68,.83,filterNoise(uv,125.,px))*saturate(1-px*30);
    float mottles=filterFbm(uv*.82+floorSlab*8.,px*.82);
    float k=.41+tint*.16+rough*.29-run*.28+mottles*.64;
    k*=1.-.5*seam-.9*bore+.56*rim-.34*pores;
    float3 L=normalize(float3(sun,1.));
    float direct=saturate(dot(h.n,L));
    float weather=filterFbm(float2(uv.x*3.2,uv.y*.28)+mottles*.20,px*3.2);
    float tide=1.-smoothstep(.13,.17,p.y+.11*rough);
    float seep=filterFbm(uv*float2(.85,.43)+.23*mottles,px*.85);
    float drainage=smoothstep(.42,.73,weather+.21*run)*smoothstep(.30,.7,seep+.10*chip);
    float aggregate=smoothstep(.54,.79,mottles+.29*seep);
    float flake=smoothstep(.33,.48,chip*aggregate);
    k*=1.-.54*drainage-.23*tide-.26*flake+.25*seamEdge;
    float abrasion=noise(uv*float2(.64,1.52)+2.1);
    k*=.58+.52*seep+.21*abrasion;
    float pores2=smoothstep(.63,.8,filterNoise(uv,75.,px))*saturate(1.-px*28.);
    k*=1.-.47*pores2*aggregate;
    k+=.12*smoothstep(.62,.69,seep)*filterNoise(uv,9.,px);
    float3 l=.123*cool*(1.+.62*h.n.x);
    float v=saturate(p.y+.11+run*.12);
    l*=lerp(.35,1.,v);
    // The opening clips the sun. Change the visible sky solid angle with the slab height.
    float reach=flags.w<.5?10.:heightGate(time)-p.y-(24.-p.z)*sun.y;
    float key=smoothstep(-.4,.5,reach);
    float strip=exp(-abs(reach)*2.9);
    float3 warmth=float3(1.,.428,.177);
    l+=warmth*(.053+.82*direct*key+.14*strip*direct)*saturate(1.+h.n.z-.45*floorSlab);
    if(flags.w>.5 && h.tag==3.) {
        float waterLevel=.23+.05*mottles+.04*chip;
        float damp=1.-smoothstep(waterLevel,waterLevel+.15*weather,p.y);
        l*=.52+.48*smoothstep(0.,.8,p.y);
        l*=1.-.36*damp;
        l*=1.-.42*exp(-abs(2.48+p.x)*9.)*step(1.81,p.z)*step(8.03,p.z);
        if(h.n.x>.5 && p.x<-.1 && p.z<8.1) {
            float blocking=smoothstep(-.11,.11,(p.y+(7.85-p.z)*sun.y)-1.);
            float shadow=1.-smoothstep(.03,.048,abs(frac(1.55*p.z-.8*p.y)-.4));
            l*=1.-.21*shadow*(1.-blocking);
            float lamp=smoothstep(.05,.37,reach)*exp(-abs(p.z-1.85)*4.);
            l+=warmth*.12*lamp*(.33+.67*chip);
        }
    }
    if(floorSlab>.5){
        float edge=exp(-max(0.,24.-p.z)*1.8);
        l=cool*(.038+rough*.017)+warmth*(.007+.02*saturate((p.z-8.)/14.)+.21*edge);
        float cuts=joint((frac(uv.x*1.4)-.5)*.714,.011,px);
        l*=1.-.62*cuts*min(1.,.012/px);
    }
    if(h.tag==4.) l=.014*cool+.26*warmth*step(.995,p.y);
    if(h.tag==2.) l*=.28;
    if(flags.w>.5 && h.tag==3. && p.z<2. && h.n.z<-.5){
        // Worn edge, efflorescence and a recessed joint with indirect sunlight.
        float wear=exp(-abs(p.x+2.48)*27.);
        float corner=smoothstep(-.085,.018,p.x+2.48+.031*chip);
        l*=1.-.37*wear;
        l+=warmth*(.09+.68*key)*corner*corner*(.64+.65*chip);
        l*=1.-.45*joint(p.x+3.94,.016,px);
        float leak=exp(-abs(p.x+3.94)*3.)*smoothstep(.19,.73,run);
        l*=1.-.7*leak;
        float spot=joint(p.x+3.94,.05*chip,px)*smoothstep(.42,.7,mottles+.19*run);
        l+=float3(.04,.032,.024)*spot;
    }
    if(flags.w>.5 && h.tag==3. && h.n.z<-.5 && p.x<-2.48 && p.z<2.) {
        float2 label=p.xy-float2(-2.84,1.6);
        float2 bb=abs(label)-float2(.117,.249);
        float box=max(bb.x,bb.y);
        float metal=1.-smoothstep(-px,px,box);
        float lip=joint(box+.016,.006,px);
        float conduit=joint(label.x+.058,.012,px)*step(.24,label.y);
        float clamp=conduit*joint(frac(label.y*1.56)-.5,.016,px);
        float grille=joint(label.x,.081,px)*joint(label.y+.115,.05,px)*step(.53,frac(53.*label.y));
        l*=1.-.48*exp(-15.*abs(box))-.14*conduit;
        l=lerp(l,cool*.074,metal);
        l=lerp(l,cool*.025,saturate(lip+grille+conduit));
        l+=.056*warmth*(clamp+lip*step(.083,label.x)+conduit*step(-.054,label.x));
        float screw=joint(length(abs(label)-float2(.088,.209)),.009,px);
        l+=float3(.23,.11,.052)*screw;
        float indicator=joint(label.y-.073,.009,px)*joint(label.x,.063,px);
        l+=float3(3.,.056,.002)*indicator+float3(.40,.026,.009)*exp(-length(float2(label.x*.54,label.y-.073))*37.);
        float stripe=1.-smoothstep(.012,.026,abs(label.y+.5));
        l+=float3(.13,.046,.009)*stripe*(1.-run)*step(-3.6,p.x)*smoothstep(.4,.58,chip+.1*mottles);
    }
    if(flags.w>.5 && h.tag==2. && p.z>20.67 && p.z<21.12 && h.n.z<-.5){
        float beacon=joint(frac(p.x*.21)-.5,.015,px*.21)*joint(p.y-heightGate(time)+.16,.035,px);
        l+=float3(4.,.16,.01)*beacon;
    }
    if(h.tag==5.) {
        float grooves=joint(frac(uv.x*5.1)-.5,.094,.05);
        l*=.41+.21*grooves;
        k=1.08-.31*drainage+.18*chip;
    }
    if(h.tag==6.) return float3(6.,1.65,.243);
    float fog=1.-exp(-max(h.t-4.,0.)*.011);
    float3 air=lerp(cool*.25,amber*.245,saturate(.48+.35*key+.29*direct));
    return lerp(l*k,air,fog);
}

float3 surroundings(float3 eye,float3 ray,Hit h,bool useCache,float aa) {
    float3 c;
    float2 sun=solar(time);
    [branch] if(h.tag>0.) c=wall(eye+ray*h.t,h,sun,aa,abs(dot(h.n,normalize(ray))));
    else c=horizon(ray.xy,radiance(ray.xy,useCache),aa);
    // Project the service cables at their own depths, in both direct and reflected views.
    if(flags.w>.5) [unroll] for(int j=0;j<3;j++) {
        float zCable=16.2+1.48*j;
        float dt=zCable-eye.z;
        float3 xyz=eye+ray*dt;
        float a=(xyz.x+2.35)/(6.4-.6*j);
        float y=heightGate(time)+.07-(.98+.63*j)*4.*a*(1.-a);
        float wire=joint(xyz.y-y,.014+.007*j,dt*aa);
        float support=step(-.03,a)*step(a,1.04)*step(dt,h.t);
        c=lerp(c,float3(.051,.033,.028),support*wire*.89);
    }
    return c;
}
float focal(){return eyeLens.w;}
float3 origin(){return eyeLens.xyz;}
float3 dirAt(float2 uv) {
    return float3((uv-float2(.5,.594))*float2(resolution.x/resolution.y,-1.)/focal(),1.);
}
float4 mirror(Vertex v,bool useCache) {
    float3 eye=origin();eye.y=-eye.y;
    float3 ray=dirAt(float2(v.uv.x,.5+v.uv.y*.5));ray.y=-ray.y;
    Hit h=world(eye,ray);
    return float4(surroundings(eye,ray,h,useCache,1.7/(resolution.y*focal())),1);
}
float4 mirrorCached(Vertex v):SV_Target {return mirror(v,true);}
float4 mirrorReference(Vertex v):SV_Target {return mirror(v,false);}

float3 floorLight(float2 pos,float3 p,float3 rd,float dist,float2 sun,float aa) {
    float2 uv=p.xz;
    float2 f=abs(frac(uv/float2(1.55,2.94)+.5)-.5)*float2(1.55,2.94);
    float footprint=aa*dist/max(.05,abs(normalize(rd).y));
    float seam=joint(min(f.x,f.y),.004,footprint)*min(1.,.006/footprint);
    float lod=min(1.,dist*dist*aa*6.);
    float field=filterFbm(uv*float2(.82,1.03),footprint);
    float grit=filterNoise(uv,83.,footprint);
    float blemish=filterFbm(uv*6.3,footprint*6.3);
    float wet=weather.z*smoothstep(.50,.588,field+.16*blemish+.059*grit);
    float g=filterNoise(uv*float2(.337,1.)+float2(time*.0173,.026*time),10.4,footprint);
    float wave=filterNoise(uv*float2(.16,1.)+float2(time*.0072,.0096*time),25.,footprint);
    float crest=(wave-.5)*(1.-.78*lod)+(g-.5)*.64;
    float2 offset=float2((g-.5)*.023,.067*crest+.038*(grit-.5));
    float rough=1.68+2.22*(1.-wet)+.36*grit;
    float2 st=(pos-float2(0.,.50))*float2(1.,2.);
    float3 c=0.;
    [branch] if(flags.z>.5) {
        float2 sea=float2(uv.x,.9*uv.y)-float2(0.,time*.29);
        float distFade=1.-smoothstep(12.,68.,dist);
        float rip=vapor(sea*float2(.52,1.87)+.4*wave,5,aa*dist);
        float2 d=float2(.041*rip,.21*rip+.051*crest)*distFade;
#ifdef FORMA_PLAYER
        d*=sceneOptics.z;
#endif
        float3 water=waterView.SampleLevel(bilinear,st+d,1.32+lod).rgb;
#ifdef FORMA_PLAYER
        water*=sceneOptics.y;
#endif
        float fresnel=.062+.78*pow(1.-saturate(-normalize(rd).y),5.);
        c=float3(.011,.019,.03)*(.87+.4*wave)+water*fresnel*(.89+.21*rip);
    } else {
#ifdef FORMA_PLAYER
        offset*=sceneOptics.z;
#endif
        float3 spec=waterView.SampleLevel(bilinear,st+offset,rough).rgb;
#ifdef FORMA_PLAYER
        spec*=sceneOptics.y;
#endif
        float3 soft=waterView.SampleLevel(bilinear,st+offset*.22,4.).rgb;
        float fresnel=.045+.86*pow(1.-saturate(-normalize(rd).y),4.);
        float light=flags.w<.5?1.:smoothstep(-.68,.64,heightGate(time)-(24.-p.z)*sun.y);
        float3 stone=lerp(float3(.054,.059,.061),float3(.023,.026,.029),wet);
        float ao=flags.w<.5?1.:smoothstep(-.15,.62,p.z<1.8?length(float2(max(0.,p.x+2.48),1.8-p.z)):abs(p.x+2.48));
        float tone=.22+.66*grit+.5*blemish;
        c=stone*tone*(.28+.39*ao)+soft*(.043+.12*light)*tone;
        c+=spec*fresnel*(.17+.82*wet)*(.64+.63*wave);
        float moss=exp(-min(f.x,f.y)*45.);
        c*=1.-.65*seam-.19*moss*(1.-wet);
        // Shallow run-off channel parallel to the left wall.
        float dl=abs(uv.x+1.84);
        float grate=1.-smoothstep(.058-aa*dist,.058+aa*dist,dl);
        if(flags.w>.5) c=lerp(c,c*(.18+.51*lerp(.43,smoothstep(.04,.15,.215-abs(frac(uv.y*10.)-.73)),1.-smoothstep(.02,.068,footprint))),grate);
    }
    return c;
}
float4 scene(Vertex v,bool useCache) {
    float2 uv=v.uv;
    float2 sun=solar(time);
    float aa=1./(resolution.y*focal());
    float3 eye=origin(), ray=dirAt(uv);
    Hit h=world(eye,ray);
    float tg=-eye.y/(abs(ray.y)<1e-6?1e-6:ray.y);
    float3 c;
    [branch] if(tg>0. && tg<(flags.z>.5?180.:20.) && tg<h.t) {
        c=floorLight(uv,eye+ray*tg,ray,tg,sun,aa);
    } else {
        c=surroundings(eye,ray,h,useCache,aa);
    }
#ifdef FORMA_PLAYER
    float receiver=tg>0. && tg<(flags.z>.5?180.:20.) ? min(tg,h.t):h.t;
    [branch] if(receiver<180. && flags.x>.5){
        float3 normal=receiver<h.t ? float3(0,1,0) : h.n;
        float3 sunRay=normalize(float3(sun.x,max(.03,sun.y),1.));
        float3 p=eye+ray*receiver+.002*normal;
        float occlusion=visibilityToSky(p,sunRay,receiver*aa);
        float ndl=saturate(dot(normal,sunRay));
        c*=lerp(1.,.45+.55*occlusion,ndl);
    }
#endif
    float2 l=ray.xy-sun;
    // Integrate the part of the view ray that can see the sun below the gate.
    float nearLight=flags.w<.5?100.:heightGate(time)-eye.y-(24.-eye.z)*sun.y;
    float limit=min(tg>0.?tg:h.t,min(h.t,24.-eye.z));
    float slope=ray.y-sun.y;
    // Smooth visibility integral across the solar disk, including rays parallel to the light.
    float segment=0.;
    [unroll] for(int i=0;i<6;i++)
        segment+=smoothstep(-.31,.31,nearLight-limit*(i+.5)*slope/6.)*(limit/6.);
    float airDepth=1.-exp(-segment*.028);
    float mist=fbm(ray.xy*float2(2.,4.)+float2(-time*.024,48.));
    float angular=exp(-length(l)*3.4);
    c+=airDepth*float3(.30,.128,.045)*angular*(.35+mist)*smoothstep(-.84,.79,nearLight+.32);
    float open=flags.w<.5?1.:smoothstep(-.045,.048,(heightGate(time)-eye.y)/(24.-eye.z)-sun.y);
    float halo=exp(-length(l)*6.1);
    float streak=exp(-abs(l.y)*143.-abs(l.x)*8.);
    c+=open*float3(1.,.458,.187)*(halo*.27+streak*.13);
    float2 off=uv-.5;
    c*=1.-.91*dot(off,off);
    c*=grade.rgb*grade.w;
    float desat=dot(c,float3(.27,.62,.11));
    c=lerp(c,desat.xxx,.028);
    c=max(c-.002,0.);
    c=c*(1.82*c+.18)/(c*(1.74*c+.50)+.16);
    c=pow(saturate(c),1./2.2);
    c=saturate((c-.17)*1.092+.178);
    c+=(hash(floor(v.pos.xy))-.5)*.021;
    return float4(c,1);
}
float4 cached(Vertex v):SV_Target {return scene(v,true);}
float4 reference(Vertex v):SV_Target {return scene(v,false);}
