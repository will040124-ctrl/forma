// A separate native-resolution optical pass over the 3D stage and premultiplied ink.
#include "scene.hlsl"
#include "camera.hlsli"
Texture2D<float4> secondStage : register(t11);
Texture2D<float4> plate : register(t3);
Texture2D<float4> letters : register(t4);
Texture2D<float4> growth : register(t5);
#define ASPECT (resolution.x/resolution.y)
#define PIX (1./resolution.y)
float win(float t,float a,float b,float c,float d) {
    return smoothstep(a,b,t)*(1.-smoothstep(c,d,t));
}
float3 baseAt(float2 uv) {return plate.SampleLevel(bilinear,uv,0).rgb;}
float4 typeAt(float2 uv) {return letters.SampleLevel(bilinear,uv,0);}
float2 square(float2 p){return p*float2(ASPECT,1);}
float2 projected(float2 p){return p/float2(ASPECT,1);}
float edge(float r,float x,float a){return 1.-smoothstep(r-a,r+a,x);}

// Service entrance 07. Paint, chips and fracture stay in the same object space at dusk.
float box2(float2 p,float2 b){float2 q=abs(p)-b;return length(max(q,0.))+min(0.,max(q.x,q.y));}
float route(float2 p,float px) {
    float2 z=p+float2(.115,0);
    float zero=abs(box2(z,float2(.039,.103))-.042)-.027;
    zero=max(zero,.006-abs(z.x));
    float bar=box2(p-float2(.108,-.144),float2(.092,.026));
    float slash=box2(float2(p.x-.114+p.y*.399,p.y-.009),float2(.028,.162));
    float seven=min(slash,bar);
    seven=max(seven,.006-abs(p.y+.044));
    return edge(0.,min(zero,seven),px);
}
float3 station(float2 p,float late,float px) {
    float broad=filterFbm(p*2.65+6.3,px*2.65);
    float crust=filterFbm(p*25.+2.1,px*25.);
    float coarse=filterNoise(p,88.,px);
    float stone=filterNoise(p,218.,px);
    float streaks=filterFbm(p*float2(10.,.95)+crust*.18,px*8.);
    float run=filterNoise(float2(p.x,p.y*.025),67.,px);
    float2 q=p*float2(.86,1.33)+float2(.392,.54);
    float2 panel=abs(frac(q+.5)-.5);
    float seams=min(panel.x,panel.y);
    float weather=.16+.28*broad+.47*crust+.29*coarse+.33*stone-.29*streaks-.23*run;
    float damp=smoothstep(.42,.71,streaks-.17*broad+.21*run);
    weather*=1.-.38*damp;
    float damage=crust*.34+coarse*.22+stone*.33+run*.11;
    weather*=1.-.67*smoothstep(.61,.8,damage);
    float3 cement=float3(.26,.322,.354)*weather;
    float2 hole=frac(q*float2(2.,1.)+.08)-.5;
    hole*=float2(.64,.75);
    float bore=length(hole)+.009*(coarse-.5);
    cement*=1.-.8*edge(.019,bore,px)+.4*edge(.003,abs(bore-.021),px)*saturate(-hole.y*70.);
    // A broken stripe still points towards the former platform.
    float2 a=p-float2(.007,.245);
    float arrow=min(box2(a+float2(.005,0),float2(.202,.014)),
                    box2(float2(a.x+abs(a.y)-.217,a.y),float2(.024,.091)));
    float stripe=max(abs(a.y)-.014,p.x+.26);
    float marking=max(route(p,px),edge(0.,min(arrow,stripe),px));
    float erosion=smoothstep(.304,.501,damage+.07*broad-.035*damp);
    float name=marking*erosion;
    float3 paint=lerp(float3(.815,.327,.092),float3(.86,.819,.681),1.-smoothstep(.165,.22,p.y));
    cement=lerp(cement,paint*(.43+.65*weather),name*.86);
    cement*=1.-.83*edge(.004,seams+.008*(crust-.57),px)+.28*edge(.002,abs(seams-.007),px);
    float crack=p.x+.29+.185*p.y+.113*(filterFbm(p*float2(2.,12.),px*12.)-.5)+.024*(coarse-.5);
    cement*=1.-.78*edge(.0027,abs(crack),px)*smoothstep(-.34,.31,p.y);
    float ivy=smoothstep(.53,.78,.51*filterFbm(p*9.+6.,px*9.)+.16*crust+.32*damp+.14*p.y+.30*p.x);
    cement=lerp(cement,float3(.068,.131,.088)*(.63+.68*crust),ivy*.86);
    float beam=p.x+.67*p.y+.195-.018*time;
    float beam2=beam+.615;
    float d=lerp(beam,beam2,late);
    float spread=smoothstep(-.057,.058,d)*(1.-smoothstep(.476,.50,d));
    float shade=filterFbm(p*float2(9.,14.)+float2(.055*sin(time*.75),3.),max(.004,px)*14.);
    float shadow=.34+.66*smoothstep(.31,.56,shade+.19-.47*p.x+.09*p.y);
    float key=spread*shadow*(1.-late);
    float3 lit=cement*lerp(float3(.81,.882,.99),float3(1.74,1.21,.768),key);
    lit+=float3(.47,.203,.054)*key*(.23+.79*weather);
    lit*=1.-.39*late;
    float shut=smoothstep(35.15,39.,time);
    float lineY=p.y;
    float slit=edge(.007+.099*(1.-shut),abs(lineY-.244),.004)*late;
    lit+=float3(.597,.236,.062)*(slit+.23*exp(-abs(p.y-.244)*21.)*late)*(1.-shut)*weather;
    lit*=.67+.33*smoothstep(-.95,-.22,p.x);
    return lit;
}
float3 veil(float2 uv,float3 c,float progress,float axis,float halfSize) {
    float u=progress*(1.+2.2*halfSize)-halfSize*1.1;
    float2 p=axis>.5?uv.yx:uv;
    float pos=p.x-u;
    float v=filterFbm(float2(pos*6.,p.y*3.2),PIX*6.+.119);
    float side=smoothstep(halfSize-.024,halfSize+.012,abs(pos));
    float3 material=float3(.082,.103,.113)*(.49+1.01*v);
    float strip=.79*exp(-abs(pos-halfSize+.027)*115.);
    material+=float3(.39,.19,.074)*strip*(.26+v);
    return lerp(material,c,side);
}
// A broken contact line hanging between the posts. Project from the same eye
// as the rail bed, so it does not travel with the clouds.
float3 yard(float2 uv,float3 c) {
    float3 ray=dirAt(uv);
    float z=12.1-eyeLens.z;
    float2 q=eyeLens.xy+ray.xy*z;
    float px=z*PIX/focal();
    float sag=.044*(q.x-3.68)*(q.x-3.68);
    float fade=win(q.x,-1.94,-1.89,8.16,8.20);
    float2 postL=q-float2(-1.915,2.176);
    float2 postR=q-float2(8.18,1.965);
    float pole=min(box2(postL,float2(.051,2.176)),box2(postR,float2(.057,1.965)));
    pole=min(pole,box2(postL-float2(0,2.015),float2(.218,.025)));
    pole=min(pole,box2(postR-float2(0,1.853),float2(.24,.025)));
    float rust=edge(0.,pole,px);
    float3 iron=float3(.138,.121,.10)+float3(.39,.264,.148)*edge(.012,abs(postL.x-.039),px);
    c=lerp(c,iron,rust);

    float y=q.y-3.04-sag;
    float wire=edge(.021,abs(y),px)*min(1.,.038/px);
    float cut=q.x-5.69;
    float fallen=q.y-(2.84+sag)+exp(min(cut,0.)*2.86)*.96;
    float secondary=edge(.016,abs(fallen),px)*min(1.,.027/px)*(1.-smoothstep(0.,.08,cut));
    float support=edge(.012,abs(frac(q.x*.57)-.5),.57*px)*win(y,-.29,-.26,-.01,.02)*step(3.,-cut);
    float limit=1.-smoothstep(5.52,5.76,q.y);
    c=lerp(c,float3(.135,.124,.107),saturate(wire+support+secondary)*fade*limit*.85);
    // Specks of pollen are carried through the opening. There is no cycle or spawn reset.
    float2 air=square(uv)+float2(-time*.044,.009*time);
    float2 cell=floor(air*7.);
    float2 spot=frac(air*7.)-.5;
    float r=hash(cell+19.);
    spot-=.26*sin(float2(61.,53.)*r+float2(.7,.42)*time);
    float mote=edge(.011*r+.004,length(spot),PIX*7.)*smoothstep(.43,.95,r);
    c+=float3(.53,.38,.18)*mote*win(time,5.,8.,29.,33.)*smoothstep(.27,.53,uv.x);
    return c;
}
// All spatial graphics, including transitions, are resolved before ink.
float4 background(Vertex v):SV_Target {
    float2 uv=v.uv;
    float t=time;
    float3 c=baseAt(uv);
    if(show.x>2.5){
        // Four fixed subpixel footprints. Both passes exclude the ink layer.
        float2 d=.303/resolution;
        c=(baseAt(uv+d)+baseAt(uv-d)+baseAt(uv+float2(d.x,-d.y))+baseAt(uv+float2(-d.x,d.y)))*.25;
        float a=dot(uv-.5,uv-.5);
        float3 mood=lerp(float3(1.03,.985,.94),float3(.93,1.01,1.075),step(5.5,show.x));
        return float4(c*mood*(1.-.27*a),1);
    }
    if(flags.w<1.5&&show.x<.5)return float4(c,1);
    float late=step(32.,t);
    float slide=show.x>.5?(show.x==1.?0.:1.):win(t,6.04,6.94,34.84,35.76);
    float travel=abs(win(t+.00833,6.04,6.94,34.84,35.76)-win(t-.00833,6.04,6.94,34.84,35.76))*1.109;
    float scale=1.036-.092*smoothstep(0.,6.52,t)+.094*smoothstep(35.3,40.,t);
    if(show.x>.5) travel=0.;
    float2 wallUV=uv+float2(slide*1.109,0.);
    float2 p=square(wallUV-float2(.712,.424))*scale;
    float wallMask=edge(1.033,wallUV.x,PIX+travel*.38);
    if(slide>.001)c=yard(uv,c);
    [branch] if(wallUV.x<1.10){
        float rim=wallUV.x-1.033;
        c*=1.-.49*exp(-abs(rim)*58.);
        // The stencilled wall can sweep over forty display pixels in one frame.
        // Integrate a short shutter along this path and band-limit the concrete.
        float offset=travel*scale*ASPECT;
        float3 s=0.;
        [branch] if(offset>PIX*.6){
            [loop] for(int tap=-3;tap<=3;++tap)
                s+=station(p+float2(tap*offset*.128,0),late,max(PIX*scale,offset*.34))/7.;
        } else s=station(p,late,PIX*scale);
        s*=1.-.61*smoothstep(-.038-travel*.38,-.036+travel*.38,rim);
        s+=float3(.774,.46,.223)*edge(.002,abs(rim+.037),PIX+travel*.32)*(1.-late*.8)*(.004/(.004+travel*.39));
        c=lerp(c,s,wallMask);
    }
    // The high canopy and low grass move at different rates, in front of the gate.
    float2 leaves=uv;
    float coverage=smoothstep(.047,.94,slide);
    leaves.x+=coverage*(eyeLens.x*.061-.011)*4.*uv.x*(1.-uv.x);
    leaves.y+=coverage*.056*(eyeLens.y-1.38);
    leaves.y=clamp(leaves.y*.979+.017,.001,.999);
    float flex=smoothstep(.012,.4,leaves.y)*(1.-smoothstep(.79,1.,leaves.y))+.11;
    leaves.x+=flex*(.009*sin(t*1.33+uv.x*19.1)+.003*sin(t*1.93+uv.y*27.9));
    leaves.y+=flex*.0038*cos(t*1.65+uv.x*11.+uv.y*17.);
    float4 plant=growth.SampleLevel(bilinear,leaves,0);
    float4 contact=growth.SampleLevel(bilinear,leaves+float2(.026,-.013),0);
    float warmth=smoothstep(.42,.82,uv.x)*(1.-smoothstep(27.,35.6,t));
    float3 leafLight=lerp(float3(.60,.8,.87),float3(1.33,1.24,.91),warmth);
    c*=1.-.38*contact.a*wallMask;
    c=c*(1.-plant.a)+plant.rgb*leafLight;
    float tone=saturate((.49-dot(c,float3(.30,.52,.18)))*2.);
    c+=float3(-.024,.021,.035)*tone*coverage;
    float haze=win(t,18.98,19.87,25.14,25.98);
    c*=lerp(float3(1.,1.,1.),float3(.78,.927,1.02),haze);
    if(show.x>.5)return float4(saturate(c*(1.-.34*dot(uv-.5,uv-.5))),1);
    // Legacy gate compositions.
    if(t>9.19&&t<10.10) c=veil(uv,c,smoothstep(9.19,10.10,t),0.,.128);
    if(t>12.29&&t<13.49) {
        float closure=win(t,12.39,12.75,13.012,13.49);
        float pos=uv.y-.478;
        float cut=.61*(1.-closure);
        float3 slab=float3(.069,.073,.084)+.065*filterFbm(uv*float2(20,7),PIX*16.);
        slab+=float3(.88,.42,.134)*exp(-abs(pos)*218.)*closure;
        c=lerp(c,slab,smoothstep(cut-.036,cut+.001,abs(pos))*saturate(closure*16.));
    }
    if(t>18.48&&t<19.74) c=veil(uv,c,smoothstep(18.48,19.74,t),0.,.159);
    if(t>25.15&&t<26.29) c=veil(uv,c,smoothstep(25.15,26.29,t),1.,.183);
    c*=1.-.34*dot(uv-.5,uv-.5);
    return float4(saturate(c),1);
}

// Five consecutive absolute frames. A symmetric triangular reconstruction
// bounds a one-frame reversal to 1/9 of a channel, independent of seek order.
Texture2D<float4> f0 : register(t6);
Texture2D<float4> f1 : register(t7);
Texture2D<float4> f2 : register(t8);
Texture2D<float4> f3 : register(t9);
Texture2D<float4> f4 : register(t10);
float4 resolve(Vertex v):SV_Target {
    float2 uv=v.uv;
    int3 p=int3(v.pos.xy,0);
    float3 c=(f0.Load(p).rgb+f4.Load(p).rgb+2.*(f1.Load(p).rgb+f3.Load(p).rgb)+3.*f2.Load(p).rgb)/9.;
    float4 type=typeAt(uv);
    if(flags.w<1.5)return float4(c*(1.-type.a)+type.rgb,1);
    float t=time;
    float late=step(32.,t);
    float slide=show.x>.5?(show.x==1.?0.:1.):win(t,6.04,6.94,34.84,35.76);
    float coverage=smoothstep(.047,.94,slide);
    float scale=1.036-.092*smoothstep(0.,6.52,t)+.094*smoothstep(35.3,40.,t);
    float2 wallUV=uv+float2(slide*1.109,0.);
    float wallMask=edge(1.033,wallUV.x,PIX);
    float inkMask=1.;
    float2 st=uv;
    float2 anchor=float2(.712,.424);
    bool onWall=inscription.y>.5;
    if(show.x>.5) {
        if(onWall){st=anchor+(uv-anchor)*scale;}
        else st=uv+float2(.004*sin(t*.68),.002*sin(t*.41));
    } else if(onWall) {
        st=anchor+(wallUV-anchor)*scale;
        inkMask=wallMask*step(st.x,1.);
    } else {
        inkMask=1.-wallMask;
        // The hand follows the concrete, at its own depth, as the dolly passes.
        float3 originAt=float3(-.3,1.3,-3.65);
        float z=t<12.8?5.6:(t<19.1?12.:7.2);
        float2 delta=eyeLens.xy-originAt.xy;
        float2 shift=delta*float2(1./ASPECT,-1.)*.61/(z-originAt.z);
        float zoom=(z-eyeLens.z)/(z-originAt.z)*.83/eyeLens.w;
        st=(uv-.5)*lerp(1.,zoom,.45)+.5+shift;
    }
    // The dried mineral ink skips aggregate and the surviving primer picks up sunlight.
    float2 safe=smoothstep(0.,.013,min(st,1.-st));
    type=typeAt(st)*inkMask*safe.x*safe.y;

    float2 surface=st*float2(ASPECT,1.);
    float grain=filterNoise(surface,271.,PIX);
    float grit=filterNoise(surface,122.,PIX);
    float wet=filterFbm(surface*float2(20,7),PIX*16.);
    float drag=smoothstep(.18,.44,.55*grain+.39*grit+.15*wet);
    float3 pigment=type.rgb*(.77+.25*grit+.11*wet);
    // Paint over a panel break loses contact along the vertical joint.
    float panelEdge=.5+focal()*(-2.48-eyeLens.x)/(ASPECT*(1.8-eyeLens.z));
    float gap=abs(uv.x-panelEdge);
    if(show.x<2.5)drag*=1.-.84*coverage*edge(.00182,gap,PIX*.63);
    float glare=dot(c,float3(.27,.6,.13));
    float4 broad=typeAt(st+float2(.002,0))+typeAt(st-float2(.002,0))+typeAt(st+float2(0,.003))+typeAt(st-float2(0,.003));
    c*=1.-.70*saturate(broad.a*.42)*smoothstep(.37,.82,glare);
    float exposure=win(t,13.1,14.08,17.94,18.73);
    float lightY=st.y-.06-.118*(t-13.2);
    float heat=exp(-abs(lightY)*22.)*exposure;
    pigment=lerp(pigment,pigment*float3(1.26,.76,.425),heat);
    float shade=typeAt(st-float2(.0014,.0021)).a*inkMask*safe.x*safe.y;
    // A trace of loose chalk leaves the wall in the same wind as the cloud bank.
    // Particle origins live in inscription space, never in the previous frame.
    float loss=inscription.x;
    float eroded=0.;
    [branch] if(loss>0.){
        float strength=.49*wet+.25*grit+.18*grain+.24*st.x;
        eroded=smoothstep(strength-.144,strength+.096,loss);
        float dust=0.;
        [unroll] for(int j=0;j<3;++j){
            float g=loss*(.52+.33*j);
            float2 source=st-float2(.17*g*g,-.034*g);
            float2 v=source*float2(ASPECT,1.)*147.;
            float2 id=floor(v);
            float r=hash(id+27.43*j);
            float2 d=frac(v)-.5+.29*sin(float2(r*51.,r*71.)+loss*3.);
            float2 loc=(id+.5)/147./float2(ASPECT,1.);
            float origin=typeAt(loc).a*smoothstep(.44,.8,r);
            dust+=origin*edge(.21,length(d),PIX*147.)*min(1.,.0025/PIX);
        }
        c+=dust*float3(.438,.329,.218)*inkMask*win(loss,.09,.5,.57,.99);
    }
    c*=1.-.63*shade*(1.-eroded);
    c=lerp(c,c*(1.-type.a)+pigment,(1.-eroded)*drag*(1.-.09*late));

    return float4(saturate(c),1.);
}

// Both cameras are evaluated at the same time. A continuous matte tracks
// a wall edge, oculus or the top of a dam, never an empty framebuffer.
float4 joinViews(Vertex v):SV_Target {
    float2 uv=v.uv;
    float u=show.y;
    float x=uv.x;
    if(show.z==4.)x=length(square(uv-float2(.59,.39)))*.813;
    else if(show.z==5.)x=1.-uv.y*.78-uv.x*.22;
    else if(show.z==6.)x=abs(uv.x-.5)*2.;
    else if(show.z==7.)x=uv.x*.67+uv.y*.33;
    else if(show.z==8.)x=uv.y;
    else if(show.z==1.)x=1.-uv.x;
    float edge=saturate(x);
    float d=lerp(-.16,1.16,u)-edge;
    float a=smoothstep(-.145,.145,d);
    float3 c=lerp(baseAt(uv),secondStage.SampleLevel(bilinear,uv,0).rgb,a);
    return float4(c,1);
}
