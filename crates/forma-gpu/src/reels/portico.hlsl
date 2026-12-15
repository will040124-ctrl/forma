// Portico: a travelling sun. All scenery and materials are drawn here.
float3 silk(float3 wall,float2 p,float len,float h,float wave,float alpha) {
    float u=p.x/len;
    if(u<0. || u>1.02) return wall;
    float v=TIME*3.67+SEED*6.3;
    float curl=(sin(10.*u-v)+.42*sin(19.*u-1.48*v)+.19*sin(32.*u-v*2.));
    float bow=u*(.04*sin(TIME*1.64)-.039);
    float mid=wave*curl*sqrt(u)+bow;
    float twist=cos(12.*u-v*1.07);
    float width=h*(.19+.84*sqrt(1-u*.93))*(.63+.28*twist+.16*abs(curl));
    float y=(p.y-mid)/max(.0001,width);
    float mask=edgeIn((abs(y)-1)*width)*edgeIn((u-1.+.036*abs(y+.17))*len);
    float fold=cos(y*5.+4.*u+curl*2.+sin(y*3.+u));
    float sun=saturate(.56+.31*twist+.26*fold-.21*y);
    float3 pigment=lerp(float3(.197,.024,.007),float3(.878,.146,.045),sun*sun);
    pigment+=float3(.377,.164,.061)*pow(saturate(fold),8)*(.36+.64*sun);
    float rim=saturate((abs(y)-.865)*13);
    pigment+=rim*float3(.18,.062,.015)*sun;
    float3 tinted=wall*float3(.96,.182,.075)+.4*pigment;
    return lerp(wall,lerp(tinted,pigment,.42+.37*sun),mask*alpha);
}
float motes(float2 p,float t) {
    float light=0.;
    [unroll] for(int j=0;j<3;j++){
        float f=j;
        float2 w=p*(18.+20.*f)+float2(t*(.39+.25*f),t*(.319+.115*f))+SEED*37.;
        float2 cell=floor(w);
        float key=hash(cell);
        float2 d=frac(w)-.5+.32*cos(float2(key*27.,key*197.)+t*.53);
        float size=.018+.045*key*key;
        float fade=.47+.48*sin(t*1.13+key*106.);
        light+=saturate(.96-dot(d,d)/(size*size))*fade*step(.69,key)*(.99-.25*f);
    }
    return light;
}
// Each view is constructed in projected space. Stone cuts and tree lines
// follow world coordinates. Only the final print grain is in screen space.
float streak(float d, float w) {
    return edgeIn(abs(d)-w);
}
float3 limestone(float2 p) {
    float f=noise(p*float2(6.,17.));
    float m=noise(p*float2(44.,133.)+3.1*f);
    float g=hash(floor(p*487.));
    float pores=smoothstep(.82,.96,m)*smoothstep(.38,.69,g);
    return float3(.93,.765,.555)*(.96+.095*f+.056*(m-.5)+.039*(g-.5)-.22*pores);
}

float3 horizon(float2 p, float drift) {
    float2 sun=p-float2(-.193+.052*SEED,.075-.044*drift);
    float radius=length(sun);
    float glow=exp(-3.2*radius);
    float3 c=lerp(float3(.31,.405,.493),float3(1.,.636,.39),smoothstep(-.61,.161,p.y));
    float haze=noise(p*float2(3.6,37.)+float2(TIME*.021,SEED*23.));
    c+=float3(.16,.193,.133)*glow+.049*(haze-.4);
    c=lerp(c,float3(1.,.958,.745),edgeIn(radius-.093));
    c+=float3(.105,.092,.049)*exp(-13.*abs(radius-.093));
    [loop] for(int i=0;i<4;i++) {
        float j=i;
        float x=p.x-.011*drift*(1.+j*j)+SEED*5.+j*4.;
        float y=.113+.059*j+.050*sin(x*4.2+j)+.042*noise(float2(x*6.4,j))
                 +.017*noise(float2(x*23.,j))+.006*noise(float2(x*86.,j));
        float3 shade=lerp(float3(.804,.49,.337),float3(.167,.143,.147),j/3.);
        shade+=float3(.30,.21,.098)*glow*(1.-.22*j);
        c=lerp(c,shade,edgeIn(y-p.y));
    }
    return c;
}

float cypress(float2 p,float h,float n) {
    float y=-p.y/h;
    float trunk=sdBox(p+float2(0.,h*.105),h*float2(.008,.111));
    float sway=.013*y*y*sin(TIME*.94+n);
    float side=abs(p.x/h+sway)-(.067+.024*noise(float2(y*25.,n)))*sqrt(saturate(1.-pow(abs(2.3*y-1.29),2.)));
    return edgeIn(min(trunk,h*max(side,max(y-1.,.126-y))));
}

// Travertine shaft with a fluted barrel, gold fillet and an Ionic neck.
float3 pier(float2 p,float sun) {
    float x=saturate(p.x*.5+.5);
    float angle=asin(clamp(2.*x-1.,-.999,.999));
    float flute=cos(angle*26.);
    float lit=pow(x,2.3)*sun;
    float fluteLight=.09*sin(angle*26.)+.14*smoothstep(.68,1.,flute);
    float ledge=min(abs(p.y-.13),abs(p.y-.86));
    float cuts=max(streak(ledge-.022,.005),streak(ledge-.045,.003));
    float cap=1.-smoothstep(.057,.065,ledge);
    float l=.112+lit*(.82+.39*fluteLight)+(.06+lit*.14)*fluteLight;
    l=lerp(l,.18+lit*.69+.31*cuts-.12*step(.025,ledge),cap);
    l*=.87+.13*smoothstep(.12,.26,p.y);
    return float3(1.,.763,.5)*l+float3(.029,.017,.031);
}

float3 arcade(float2 uv,float t) {
    float a=smoothstep(0.,4.1,t);
    float2 p=scaled(uv-float2(.775-.028*a,.67));
    float3 c=horizon(p+float2(-.204,.127),a);
    // Camera moves along the colonnade. A procession of real openings,
    // keystones and inner reveals shares one vanishing point with the floor.
    float forward=.29*a;
    float depth=.38/max(.0008,p.y)+forward;
    float lateral=p.x*(depth-forward);
    float joint=min(abs(frac(depth*1.6)-.5),abs(frac(lateral*2.1)-.5));
    float block=hash(floor(float2(depth*1.6,lateral*2.1)+.5));
    float stripe=smoothstep(.12,.18,frac((depth+lateral*.7-.14*a)*.68));
    float b=saturate(1.1+lateral*2.7);
    float3 floorTone=lerp(float3(.103,.071,.072),float3(.993,.68,.394),stripe*b);
    floorTone*=.95+.10*block-.36*(1.-smoothstep(0.,.027,joint));
    floorTone+=float3(.17,.092,.047)*exp(-abs(lateral)*4.);
    c=lerp(c,floorTone,smoothstep(.022,.047,p.y));
    float opening=.36;
    [loop] for(int i=9;i>=0;i--) {
        float d=1.28+float(i)*.89-forward;
        float2 v=p*d+float2(.109-.065*a,.311);
        float2 arch=float2(v.x,min(v.y,0.));
        float r=length(arch)-opening;
        float inner=edgeIn(-r/d);
        float outer=edgeIn((v.y-.691)/d);
        if(inner*outer>.001) {
            float rim=smoothstep(.0,.029,r)*smoothstep(.059,.032,r);
            float forwardFace=saturate(.6+v.x*1.8+v.y*.13);
            float bounce=.14+.055*cos(v.y*4.)+.04*SEED;
            float3 masonry=float3(.105,.072,.069)+float3(.32,.158,.058)*saturate(.8+v.x)*bounce;
            float3 vault=lerp(float3(.156,.093,.06), float3(.93,.624,.337),forwardFace);
            float radial=atan2(arch.x,max(.0001,-arch.y))/PI;
            float keystone=abs(frac(radial*19.+.5)-.5);
            vault*=.82+.12*hash(floor(radial*19.+.5).xx)-.32*(1.-smoothstep(0.,.032,keystone));
            vault+=float3(.43,.32,.19)*(streak(r-.066,.002)+streak(r-.081,.001));
            float3 barrel=pier(float2(1.-(r-.014)*15.,v.y/.691),.78);
            float3 carved=lerp(vault,barrel,smoothstep(-.006,.008,v.y));
            float ledge=streak(v.y-.014,.002)+streak(v.y-.025,.003);
            carved+=float3(.48,.292,.114)*ledge*step(r,.192);
            masonry=lerp(masonry,carved,smoothstep(.163,.112,r));
            masonry+=float3(.31,.18,.09)*rim;
            // Perspective foreshortening also attenuates the carved detail.
            masonry=lerp(masonry,float3(.987,.638,.326),.58*smoothstep(1.,11.,d));
            c=lerp(c,masonry,inner*outer);
        }
    }
    float2 wall=p*(1.28-forward);
    float shade=smoothstep(-.006,.012,wall.x+.93+.31*wall.y+.14*a);
    float flank=smoothstep(-.84,-.71,wall.x);
    c*=lerp(float3(.42,.49,.71),1.,.18+.82*shade);
    c+=float3(.038,.018,.008)*flank;
    c*=.77+.282*limestone(wall);
    float2 knot=float2((-.109+.065*a-.414)/(1.28-forward),-.155/(1.28-forward));
    c=silk(c,float2(knot.x-p.x,p.y-knot.y),.35+.086*a,.035,.039,.97);
    return c;
}

float3 stairs(float2 uv,float t) {
    float a=smoothstep(3.8,6.79,t);
    float2 p=scaled(uv-.5);
    float2 v=rotate(p,-.36+.053*a);
    v.y+=.153*a;
    float z=v.y*(9.32-1.46*v.y);
    float f=frac(z), id=floor(z);
    float riser=smoothstep(.788,.808,f);
    float x=v.x*(1.-.21*v.y);
    float2 slab=float2(x, .1*(id+min(f,.8)));
    float joint=abs(frac(x*1.4+.5*frac(id*.5)+.093*id)-.5);
    float3 stone=limestone(slab*1.53);
    float cut=1.-smoothstep(.0002,.0036,joint);
    stone*=.956+.08*hash(float2(floor(x*1.4+id*.093),id))-.27*cut;
    stone*=1.-.15*exp(-22.*f)-.34*riser+.105*exp(-80.*abs(f-.79));
    // A cast portico bends over each tread and riser.
    float shadow=x+(.64-.13*a)*(v.y-.035*(f-.5)+.052*riser*(1.-f)*5.)+.365-.315*a;
    float pen=.004+.009*abs(v.y);
    float sun=smoothstep(-pen,pen,shadow);
    float bars=smoothstep(.034,.041,abs(shadow+.186));
    float light=max(sun,.82*(1.-bars));
    float3 c=stone*lerp(float3(.22,.173,.19),float3(1.14,.992,.811),light);
    c+=float3(.085,.039,.012)*exp(-3.*abs(shadow-.03));
    float2 flag=rotate(p+float2(ASPECT*.52,-.291+.14*a),-.34);
    c=silk(c,flag,.66+.12*a,.103,.046,.95);
    return c;
}

float3 reflection(float2 uv,float t) {
    float a=smoothstep(5.7,8.,t);
    float2 p=scaled(uv-float2(.5,.474));
    float2 st=rotate(p,.064*(1.-a));
    float wave=sin(st.y*128.+TIME*1.54+4.*sin(st.x*22.+TIME*.41));
    float rip=noise(st*float2(18.,129.)-float2(TIME*.071,.52*TIME));
    float2 q=st+float2(.003*wave,.024*(rip-.46))*(1.-.83*a);
    float r=length(q);
    float disc=.31+.045*a;
    float halo=exp(-12.*abs(r-disc));
    float3 c=limestone(st)*float3(.242,.162,.15);
    float caustic=exp(-46.*abs(r-disc+.026+.008*wave));
    c=lerp(c,float3(1.,.723,.401)*(.965+.077*rip)+.12*limestone(q),
        smoothstep(.014,-.012,r-disc));
    c+=float3(.197,.14,.066)*(halo+caustic*.7);
    float2 o=st+float2(.39,-.072);
    float pool=length(o);
    float u=frac(TIME*.228);
    float ring=sin(134.*pool-TAU*TIME*.912);
    float w=ring*exp(-17.*abs(pool-u*.616))*sin(u*PI);
    c+=float3(.28,.187,.088)*w;
    return c*(.79+.21*a);
}

// A hemispherical vault viewed along its axis. Each coffer has a lintel,
// nested mouldings, a shadowed well and a differently illuminated splay.
float3 vault(float2 uv,float t) {
    float a=smoothstep(7.99,8.77,t);
    float2 p=scaled(uv-float2(.5,.474));
    float2 q=rotate(p,-.134+.185*a)*(.627+.49*a);
    float r=max(length(q),.0001);
    float2 n=q/r;
    float theta=atan2(q.y,q.x);
    float azimuth=theta/TAU*28.;
    float row=log2(r/.269)*3.31;
    float ring=floor(row);
    float2 uvBox=float2(frac(azimuth),frac(row))-.5;
    float2 cell=abs(uvBox);
    float d=.449-max(cell.x,cell.y);
    float bevel=(cell.x>cell.y ? sign(uvBox.x)*(-n.y*.86+n.x*.51)
                              : sign(uvBox.y)*(n.x*.86+n.y*.51));
    float radial=dot(n,float2(-.866,.50));
    float grazed=smoothstep(-.74,.98,radial);
    float apron=smoothstep(.23,.46,r);
    float3 gold=float3(1.,.687,.333);
    float3 rock=float3(.218,.149,.127)+float3(.485,.289,.104)*grazed;
    float trapped=.62+.38*hash(float2(floor(azimuth),ring));
    float relief=1.-.39*smoothstep(.0,.028,d)-.31*smoothstep(.13,.154,d)
        +.46*smoothstep(.163,.21,d)*trapped;
    relief+=bevel*(.47*smoothstep(.09,.056,abs(d-.069))+
                   .30*smoothstep(.043,.024,abs(d-.178)));
    relief+=.44*smoothstep(.033,.0,abs(d-.106))+.41*smoothstep(.022,.0,abs(d-.019));
    float3 c=rock*relief*(1.-.30*apron);
    float band=abs(frac(row+.5)-.5);
    c+=gold*(.19+.21*grazed)*smoothstep(.034,.006,band);
    if(r<.269) {
        float cornice=.2+.18*grazed+.25*smoothstep(.246,.25,r);
        cornice+=.39*streak(r-.238,.002)+.22*streak(r-.258,.0012);
        cornice+=.11*step(.37,frac(azimuth*4.))*step(.247,r)*step(r,.257);
        c=gold*cornice;
    }
    c*=.83+.19*limestone(rotate(q,1.2));
    float aperture=.216;
    c=lerp(c,float3(1.,.967,.837)-.16*float3(.3,1.,1.)*q.y,edgeIn(r-aperture));
    c+=gold*(.65*exp(-37.*abs(r-aperture))+.57*streak(r-.223,.0023));
    float2 ray=rotate(p,.60+.043*cos(TIME*.31)+SEED*.1);
    float cone=saturate(1.+1.6*ray.x);
    float mist=exp(-5.9*abs(ray.y+.027)) * smoothstep(.065,-.32,ray.x);
    float shaft=noise(float2(63.*ray.y/(1.42-min(.25,ray.x)),TIME*.099));
    c+=gold*(.48+.44*shaft+.09*cone)*mist;
    c+=gold*(.045+.106*grazed)*exp(-2.1*abs(r-.29));
    return c;
}

// Incised laurel leaves are two opposed lancets around a cut midrib.
float3 marble(float2 uv,float t) {
    float a=smoothstep(9.16,12.25,t);
    float2 p=scaled(uv-float2(.775-.056*a,.614-.09*a));
    float2 v=rotate(p,-.24+.095*a)*(.86+.155*a);
    float r=length(v);
    float theta=atan2(v.x,v.y+.0001);
    float plane=v.x+.52*v.y+.452-.268*a;
    float sun=smoothstep(-.016,.032,plane);
    float3 c=limestone(v)*lerp(float3(.148,.135,.167),float3(.982,.807,.574),sun);
    c*=.96+.04*sin(v.y*31.+noise(v*12.)*3.);
    float fluting=abs(frac((v.x+.42)*21.)-.5);
    c*=1.-.135*smoothstep(.41,.49,fluting)*smoothstep(.37,.41,abs(v.x));
    float cut=abs(r-.302)-.0023;
    cut=min(cut, min(abs(r-.192)-.0017,abs(r-.18)-.0009));
    float relief=0.;
    [unroll] for(int j=0;j<2;j++) {
        float s=2.*float(j)-1.;
        float u=abs(theta)*5.3+.46*j;
        float2 leaf=rotate(float2((r-.302)-s*.038,(frac(u)-.48)*.057),-.86*s);
        float d=abs(leaf.x)*.45+leaf.y*leaf.y*4.5-.009;
        float mask=edgeIn(d)*smoothstep(2.94,2.65,abs(theta));
        float ridge=1.-smoothstep(.0,.002,abs(leaf.x));
        relief+=mask*(.117+.35*leaf.x*58.+.184*ridge+.14*sin(leaf.y*870.+abs(leaf.x)*284.));
        cut=min(cut,max(abs(d)-.0006,abs(theta)-2.78));
    }
    float star=abs(frac(theta/TAU*24.+.5)-.5);
    float spokes=.069+(.085-.105*star*1.45)*(.86+.14*cos(theta*12.));
    float medallion=streak(r-.061,.0025)+streak(r-spokes,.0014);
    c*=1.+relief-.59*edgeIn(cut)-.18*medallion;
    c+=float3(1.,.738,.396)*(.284*streak(cut-.003,.001)+.30*medallion+.073*exp(-17.*abs(plane)));
    return c;
}

float3 plains(float2 uv,float t) {
    float a=smoothstep(11.87,16.,t);
    float2 p=scaled(uv-.5);
    float3 c=horizon(p,a);
    // The distant aqueduct and the near terrace cross the screen at
    // different velocities, while the sun stays close to the optical axis.
    float2 v=p+float2(.054*a,.0);
    float pitch=.105+.01*v.x;
    float h=.197+.053*v.x;
    float slit=length(float2((frac(v.x/pitch)-.5)*pitch,min(0.,v.y-h-.045)));
    float bridge=edgeIn(max(h-v.y,.037-slit))*smoothstep(.36,.21,v.y);
    c=lerp(c,float3(.341,.203,.151)+.12*streak(v.y-h-.007,.002),bridge);
    float floorY=.374-.049*a+.028*p.x;
    [loop] for(int j=0;j<7;j++){
        float k=float(j);
        float x=-.418+.11*a+.066*k+.044*sin(3.2*k+SEED*3.3);
        float tall=.121+.183*hash(float2(k+1.,5.));
        float tree=cypress(float2(p.x-x,p.y-floorY),tall,k);
        c=lerp(c,float3(.092,.105,.091)+float3(.134,.067,.017)*smoothstep(-.007,.017,p.x-x),tree);
    }
    float ledge=p.y-floorY;
    float3 wall=lerp(float3(.86,.48,.232),float3(.211,.123,.101),smoothstep(.007,.013,ledge));
    wall+=.12*streak(ledge-.025,.0016)+.052*streak(ledge-.034,.003);
    c=lerp(c,wall,edgeIn(-ledge));
    float column=-.407*ASPECT-.083*a;
    float shaft=(p.x-column)/.068;
    float capital=step(p.y,-.26)+step(.265,p.y);
    float o=abs(shaft)-1.-.32*capital;
    float3 drum=pier(float2(shaft,p.y*.98+.43),1.1)*limestone(p);
    c=lerp(c,drum,edgeIn(o*.068));
    float roof=p.y+.399+.143*(p.x-column)-.034*a;
    c=lerp(c,float3(.136,.087,.076)+.16*streak(roof+.013,.0035),
           edgeIn(max(roof,p.x-column-.302)));
    float2 ribbon=p-float2(column+.057,-.062+.038*a);
    c=silk(c,ribbon,min(.59,ASPECT*.31),.027,.024,.985);
    [unroll] for(int i=0;i<5;i++){
        float j=float(i);
        float2 bird=p-float2(-.47+.22*a+.05*j,-.234+.061*sin(j*1.21+a));
        float x=abs(bird.x);
        float y=bird.y+.004*sin(TIME*4.6+j*3.)*saturate(x*109.)+.002*sin(x*273.);
        c=lerp(c,float3(.107,.084,.074),edgeIn(abs(y)-.00087)*smoothstep(.013,.003,x)*.85);
    }
    return c;
}
// Whole-song edit. One camera passes between eight locations.
// 6 looks back from inside the arcade, 7 isolates the relief in the bridge.
// The two sides of a join share the same wind, dust and sun position.
float3 passage(float2 uv, int shot, float phase) {
    float a=smoothstep(0.,1.,phase);
    float2 q=uv;
    float aspectFit=min(1.,1.772/ASPECT);
    float3 result=0.;
    [branch] if(shot==0 || shot==6) {
        if(shot==6) q=uv*(.79-.105*a)+float2(.165+.106*a,.074+.048*a);
        result=arcade(q,shot==0 ? 4.1*phase : 1.4+2.7*phase);
    } else if(shot==1) result=stairs(q,3.86+2.52*phase);
    else if(shot==2 || shot==3) {
        // Match cut from the circle on the pavement into the oculus.
        // Keep the masonry in frame on the wide player card.
        q=(q-float2(.5,.474))*aspectFit+float2(.5,.474);
        if(shot==2) {
            q=(q-float2(.5,.474))*(.78+.20*a)+float2(.5,.474);
            result=reflection(q,6.62+1.38*phase);
        } else result=vault(q,7.99+.78*phase);
    } else if(shot==5) result=plains(q,11.87+4.13*phase);
    else {
        if(shot==7) q=uv*(.60+.16*a)+float2(.219-.119*a,.187-.089*a);
        result=marble(q,shot==4 ? 9.16+3.09*phase : 10.03+2.22*phase);
    }
    return result;
}

float4 stage_ps(float4 pos:SV_Position):SV_Target {
    float2 uv=local(pos);
    int shot=(int)camera.w, arriving=(int)edit.y;
    bool song=arriving>=0;
    float2 p=scaled(uv-.5);
    float progress=camera.x;
    float3 gold=float3(1.,.654,.315);
    float edge=-1., k=0., phase=motion.w, nextPhase=0., hem=0.;
    if(song && edit.x>0.) {
        // A penumbra crosses the frame. The last join expands from the
        // oculus. Its corners must be fully open before the cut.
        float d=arriving==3 ? length(uv-float2(.5,.474))*1.31 :
            arriving==1 ? .68*(1.-uv.y)+.32*uv.x : .73*uv.x+.27*uv.y;
        edge=edit.x*1.52-d-.26;
        k=smoothstep(-.23,.23,edge);
    } else if(!song) {
        float t=camera.x;
        if(t>=15.57) {
            shot=5;
            k=smoothstep(.0,.21,smoothstep(15.57,16.,t)*1.21-uv.x);
        } else if(t>=11.81) {
            shot=4;
            k=smoothstep(0.,.26,smoothstep(11.81,12.39,t)*1.27-uv.x);
        } else if(t>=9.22) {
            shot=3;
            float j=smoothstep(9.22,9.72,t)*1.39-(.64*uv.x+.52*uv.y);
            k=smoothstep(.0,.223,j);
            edge=j-.1;
        } else if(t>=7.974) {
            shot=2;
            k=smoothstep(7.974,8.042,t);
        } else if(t>=5.92) {
            shot=1;
            k=smoothstep(0.,.27,smoothstep(5.92,6.53,t)*1.27-uv.y);
        } else {
            shot=0;
            float2 f=rotate(p,.47);
            float d=f.y+.093*sin(4.*f.x+TIME*4.)+.95-1.9*smoothstep(3.68,4.19,t);
            k=smoothstep(.028,-.028,d);
            hem=smoothstep(.132,.034,abs(d))*step(3.68,t)*step(t,4.19);
        }
        arriving=shot==5 ? 0 : shot+1;
        float a=saturate(t/4.1);
        float b=saturate((t-3.86)/2.52);
        float c=saturate((t-6.62)/1.38);
        float d=saturate((t-7.99)/.78);
        float e=saturate((t-9.16)/3.09);
        float f=saturate((t-11.87)/4.13);
        phase=shot==0?a:shot==1?b:shot==2?c:shot==3?d:shot==4?e:f;
        nextPhase=shot==0?b:shot==1?c:shot==2?d:shot==3?e:shot==4?f:0.;
    }
    float3 c=0.;
    // Both edits share a single shader body. Shade twice only in the overlap.
    [loop] for(int j=k>=1. ? 1 : 0;j<=(k>0. ? 1 : 0);j++) {
        c+=passage(uv,j==0 ? shot : arriving,j==0 ? phase : nextPhase)*(j==0 ? 1.-k : k);
    }
    if(!song) {
        float t=camera.x;
        c=lerp(c,float3(.523,.065,.021),hem);
        c+=gold*.17*exp(-18.*abs(edge));
        float beam=exp(-6.*abs(p.x+.62*p.y-.154*sin(TIME*.64)));
        c+=gold*motes(p,TIME)*(.058+beam*.41);
        c*=1.-.226*dot(uv-.5,uv-.5);
        c+=grain(uv)*(.017+.09*c);
        float reveal=readability(uv);
        if((t>=4.0 && t<6.) || (t>=8. && t<9.47) || t>=12.12)
            c=lerp(c,float3(1.,.782,.586),.265*reveal);
        else c*=1.-.24*reveal;
        return pigment(pos,c);
    }
    c*=1.-.23*(1.-smoothstep(.0,.22,abs(edge+.04)));
    c+=gold*.14*(1.-smoothstep(.0,.095,abs(edge-.06)));

    // Dawn in deep shade, amber on the landing, daylight at the vault.
    float noon=smoothstep(.42,1.,progress);
    c*=lerp(float3(.79,.77,.86),float3(1.05,1.01,.99),smoothstep(0.,.53,progress));
    c+=noon*float3(.005,.028,.058);
    float energy=motion.y*(1.-edit.w);
    float accent=edit.z*(1.-edit.w);
    float2 syllable=float2(inks[2].a,inks[3].a);
    float2 delta=scaled(uv-syllable);
    float s=lerp(.91,-.71,progress);
    float along=p.x-s*p.y;
    float column=along+.51-1.03*progress+.085*cos(.23*TIME+SEED*TAU);
    float rays=noise(float2(column*25.,TIME*.064+SEED));
    float shaft=exp(-8.8*abs(column))*(.47+.53*rays);
    float glint=exp(-11.*abs(delta.x-s*delta.y))*exp(-3.8*abs(delta.y))*inks[0].a;
    c+=gold*(shaft*(.066+.13*energy+.04*accent)+glint*(.064+.12*HIT));
    c+=gold*motes(p,TIME)*(.031+shaft*(.36+.33*energy)+glint*(.29+.24*HIT));
    c*=1.-.27*dot(uv-.5,uv-.5);
    // A soft well around the inscription keeps the edge of a passing
    // shadow from changing polarity beneath a sustained line.
    bool light=inks[3].r>.5;
    float reveal=readability(uv);
    float3 ground=light ? float3(.988,.797,.594) : float3(.102,.059,.036);
    float lum=dot(c,float3(.27,.61,.12));
    float correction=light ? 1.-smoothstep(.25,.69,lum) : smoothstep(.12,.6,lum);
    c=lerp(c,ground,(.23+.56*correction)*reveal);
    c+=grain(uv)*(.012+.107*c);
    return pigment(pos,c);
}
