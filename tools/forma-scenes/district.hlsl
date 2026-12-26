#include "scene.hlsl"
#include "camera.hlsli"
struct Input3 {float3 p:POSITION;float3 n:NORMAL;float mat:TEXCOORD0;};
struct V3 {
    float4 screen:SV_Position;
    float3 p:TEXCOORD0;
    nointerpolation float3 n:TEXCOORD1;
    nointerpolation float mat:TEXCOORD2;
    float trim:SV_ClipDistance0;
};
float3 shadowSpace(float3 p){
    float3 u=normalize(cross(float3(0,1,0),light3.xyz));
    float3 v=cross(light3.xyz,u);
    float3 q=p-float3(0,12,12);
    return float3(dot(q,u)/61.,dot(q,v)/61.,.5-dot(q,light3.xyz)/352.);
}
float4 shadowVS(Input3 a):SV_POSITION{return float4(shadowSpace(a.p),1);}
V3 buildingVS(Input3 a){
    float3 p=a.p-eye3.xyz;
    float z=dot(p,front3.xyz);
    float2 xy=float2(dot(p,side3.xyz),dot(p,up3.xyz))*eye3.w*2.;
    xy.x*=resolution.y/resolution.x;
    V3 v;
    v.trim=show.y>.5?a.p.y-show.z-.011:1.;
    v.screen=float4(xy,(z-.13)*1.0004,z);v.p=a.p;v.n=a.n;v.mat=a.mat;
    return v;
}
Texture2D<float4> lowerView:register(t13);
Texture2D<float> shadowDepth:register(t12);
SamplerComparisonState solarCmp : register(s1);
float visibility(float3 p,float incidence){
    float3 q=shadowSpace(p);
    float2 uv=q.xy*float2(.5,-.5)+.5;
    float d=q.z-(.00014+.00062*(1.-incidence));
    float v=0;
    [unroll] for(int i=-1;i<=1;i++) [unroll] for(int j=-1;j<=1;j++)
        v+=shadowDepth.SampleCmpLevelZero(solarCmp,uv+float2(i,j)*.00068,d);
    return lerp(v/9.,1.,smoothstep(.86,.995,max(abs(q.x),abs(q.y))));
}
static const float3 teal=float3(.047,.118,.152);
static const float3 day=float3(1.,.521,.246);
float3 horizonFog(float3 ray){
    float heat=exp(-length(ray-light3.xyz)*2.77);
    float3 a=float3(.376,.246,.162)+day*.40*heat;
    float3 b=float3(.145,.226,.252)+day*.18*heat;
    return lerp(a,b,step(5.5,show.x));
}
float3 dusk(float3 c,float2 uv,float3 dir,float distance){
    float night=show.x==6?.84:show.x==7?.63:.12;
    float glow=length(dir-light3.xyz);
    float depth=1.-exp(-max(distance-7.,0.)*(.0041+night*.00098));
    float3 mist=lerp(float3(.245,.157,.107),float3(.09,.167,.19),night);
    depth=1.-(1.-depth)*(1.-.37*smoothstep(47.,137.,distance));
    float rays=exp(-glow*2.7);
    c=lerp(c,mist+day*rays*.45,depth*.91);
    c+=day*(.126*rays*rays+exp(-glow*11.)*.213)*smoothstep(.018,.20,depth);
    c*=max(.3,1.-.83*dot(uv-.5,uv-.5));
    float3 x=max(0.,c*(1.06-night*.27)-.002);
    x=x*(2.13*x+.119)/(x*(2.1*x+.69)+.184);
    return pow(saturate(x),.48);
}
float4 highSky(Vertex v):SV_Target{
    float2 p=(v.uv-.5)*float2(resolution.x/resolution.y,-1.)/eye3.w;
    float3 dir=normalize(front3.xyz+p.x*side3.xyz+p.y*up3.xyz);
    float night=show.x==6?.82:show.x==7?.65:.12;
    float rad=length(dir-light3.xyz);
    float2 q=dir.xz/(max(.0,dir.y)+.191);
    q+=float2(1.2*dir.x,-1.8*dir.y)*smoothstep(.22,.03,dir.y);
    float2 u=1.07*q+float2(.013*time,1.318);
    float px=max(length(ddx(u)),length(ddy(u)));
    float a=vapor(u,6,px);
    float b=vapor(u*2.03+.21*a+float2(0.,.005*time),6,px*2.);
    float detail=vapor(u*3.87+float2(a,b)*.22,5,px*4.);
    float h=smoothstep(-.146,.43,a+.37*b+.13*detail+.088+weather.x-.456);
    float3 base=lerp(float3(1.45,.677,.284),float3(.03,.078,.114),saturate(.63*night+1.86*dir.y));
    float3 sky=lerp(base,float3(.031,.046,.059)+.11*b*b,h);
    float glow=exp(-rad*3.74);
    float disk=1.-smoothstep(.039,.043,rad);
    sky+=day*(1.1*glow+glow*.47*abs(b)+.4*glow*abs(detail)+11.*disk)*(1.-.87*h);
    sky+=day*exp(-abs(h-.56)*5.)*glow*.59;
    sky=lerp(sky,lerp(float3(1.37,.61,.265),teal*3.,night),1.-smoothstep(-.17,.055,dir.y));
    float airBand=1.-smoothstep(.001,.121,dir.y);
    sky=lerp(sky,lerp(float3(.92,.514,.26),float3(.23,.305,.342),night)+day*glow*.43,airBand);
    float ridges=.022+.182*vapor(float2(dir.x*2.,2.61),7,1./resolution.y);
    float low=1.-smoothstep(ridges-.065,ridges+.006,dir.y);
    float3 ridge=lerp(.58*float3(.31,.166,.074),teal*.79,night);
    sky=lerp(sky,ridge+day*.27*glow,low);
    sky=lerp(sky,lerp(float3(.167,.123,.102),float3(.066,.122,.155),night),1.-smoothstep(-.09,.05,dir.y));
    return float4(lerp(dusk(sky,v.uv,dir,10.),horizonFog(dir),1.-smoothstep(.005,.147,dir.y)),1);
}
float4 facades(V3 v):SV_Target{
    float2 pixelUV=v.screen.xy*float2(1.,resolution.x/resolution.y)/show.w;
    float3 p=v.p;
    float dist=length(p-eye3.xyz);
    float3 dir=(p-eye3.xyz)/dist;
    float3 n=v.n;
    if(dot(dir,n)>0)n=-n;
    float2 uv=abs(n.y)>.74?p.xz:float2(dot(p,normalize(float3(n.z,0,-n.x)+.000001)),p.y);
    float px=dist/(resolution.y*eye3.w*max(.065,abs(dot(n,dir))))*(show.y>.5?2.5:1.);
    float2 panel=abs(frac(uv/float2(3.,1.5)+.5)-.5)*float2(3.,1.5);
    float2 holes=frac(uv/float2(1.5,.75))-.5;
    float hole=joint(length(holes*float2(1.5,.75)),.032,px)*saturate(.034/px);
    float seam=joint(min(panel.x,panel.y),.008,px)*saturate(.013/px);
    float grit=filterNoise(uv,74.,px);
    float limestone=filterFbm(uv*.42,px*.42);
    float aggregate=filterFbm(uv*4.77,px*4.77);
    float run=filterFbm(uv*float2(1.67,.087)+.128*limestone,px*1.66);
    float rust=smoothstep(.48,.75,run+.17*limestone-.16*aggregate);
    float flow=filterNoise(uv*float2(1.,.044),5.6,px);
    float k=(.108+.68*limestone+.55*aggregate+.17*grit)*(1.-.59*rust-.32*seam-.67*hole);
    k*=1.16-.42*flow+.19*filterFbm(uv*float2(2,3),px*3.);
    float stains=filterFbm(uv*float2(.38,.065)+float2(6,.3),px*.38);
    k*=1.3-.64*stains-.39*smoothstep(.52,.676,run-.1*aggregate);
    float3 paint=float3(.59,.583,.552)*k;
    paint*=1.-.22*joint(panel.x,.011,px)*saturate(.021/px);
    paint*=.91+.095*smoothstep(.01,.1,min(panel.x,panel.y));
    float waterline=1.-smoothstep(1.28,1.91,p.y+.53*run+.15*aggregate);
    paint*=1.-waterline*float3(.63,.42,.49);
    float3 add=0;
    if(v.mat==0. && abs(n.y)<.3){
        float paintBand=joint(abs(frac(uv.y/8.-.24)-.5)*8.,.127,px);
        float worn=smoothstep(.33,.57,aggregate-.145*run);
        paint=lerp(paint,float3(.73,.189,.021)*k,paintBand*worn*.89);
    }
    float2 cell=uv/float2(.76,2.9);
    float2 grid=frac(cell);
    float2 center=abs(grid-.5);
    float pane=(1.-smoothstep(.413-px,.413+px,center.x))*(1.-smoothstep(.122-px,.122+px,center.y));
    pane=lerp(pane,.2,smoothstep(.12,.39,px));
    float key=hash(floor(cell)+13.);
    if(v.mat==1.)paint*=.23;
    if(v.mat==2.)add=float3(4.,.83,.145);
    if(v.mat==3.){
        float floorRib=joint((grid.y-.754)*2.9,.118,px);
        paint*=.77-.6*pane-.34*floorRib;
        float blinds=filterNoise(float2(uv.x*.055,uv.y),11.,px);
        add=day*smoothstep(.86,.987,key)*pane*(1.-smoothstep(.12,.36,px))*(.13+.69*blinds);
        paint*=.53+.69*flow;
        add+=float3(.01,.024,.033)*pane;
    }
    if(v.mat==4.)paint*=float3(1.21,.33,.08);
    if(v.mat==6.)paint*=float3(.34,.47,.39);
    if(v.mat==7.)paint*=lerp(float3(.14,.17,.16),float3(1.44,.57,.085),smoothstep(.42-px,.42+px,frac(uv.x+.73*uv.y)));
    if(v.mat==8.)add=1.;
    float incidence=saturate(dot(n,light3.xyz));
    float sun=visibility(p+n*.045,incidence);
    float ao=.54+.46*smoothstep(-1.,8.,p.y);
    float ambient=1.+.42*n.y+.24*dot(n,float3(-.65,0,-.49));
    float3 fill=float3(.076,.132,.175)*ambient;
    float warmth=show.x==6?.38:1.;
    if(show.x==7.||show.x==8.)fill*=float3(.61,.83,.87);
    float3 c=paint*(fill*ao*(.48+.52*sun)+day*(incidence*1.94+.084)*sun*warmth)+add;
    c+=paint*float3(.05,.039,.021)*saturate(-n.y);
    c*=1.-.21*saturate(1.-p.y*.85);
    float3 fogLift=lerp(float3(.037,.023,.012),float3(.008,.019,.022),step(5.5,show.x));
    c+=fogLift*(1.-smoothstep(-13.,11.,p.y))*smoothstep(11.,71.,dist);
    if(show.x==6)c+=float3(.143,.077,.025)*exp(-abs(p.y-9.)*.69)*sun;
    if(v.mat==5.){
        float2 field=p.xz*float2(.24,.59)+float2(.091,-.26)*time;
        float rip=vapor(field,4,px*.48)+.37*vapor(field*2.4,3,px*1.14);
        float fine=vapor(field*float2(1.3,3.5)+float2(.03*time,2),4,px*1.38);
        float2 duv=float2(.008*fine,.027*rip+.01*fine)*smoothstep(2.,18.,dist);
        float2 coord=pixelUV;
        float3 mirror=lowerView.SampleLevel(bilinear,coord+duv,lerp(.46,1.77,saturate(dist*.009))).rgb;
        float Fresnel=.25+.68*pow(saturate(1.+dir.y),3.);
        float3 wet=lerp(float3(.039,.091,.106),mirror*float3(.86,.93,.97),Fresnel);
        float3 ref=reflect(dir,normalize(float3(.032*fine,1,.074*rip)));
        wet+=day*exp(-length(ref-light3.xyz)*21.)*(.38+.68*sun);
        wet*=1.+.062*rip+.09*fine;
        return float4(lerp(wet,horizonFog(dir),smoothstep(37.,98.,dist)),1);
    }
    float3 toned=dusk(c,pixelUV,dir,dist);
    float farMist=smoothstep(61.,164.,dist);
    float altitude=1.-smoothstep(-8.,19.,p.y);
    float groundMist=altitude*smoothstep(23.,105.,dist);
    float extinction=1.-(1.-.86*farMist)*(1.-groundMist);
    float3 graded=saturate(toned*1.14-.045);
    return float4(lerp(graded,horizonFog(dir),extinction),1);
}
