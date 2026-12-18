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

#ifdef FORMA_CINEMA
// The portico study uses a deterministic clock, even through the overlaps.
// Painted architecture is in native 1672 x 941 plates. World units in front
// of it are measured in view heights. The principal point is not mirrored.
static const float ROMAN_AR = 1672./941.;
static const float3 ochre = float3(1.,.709,.391);

float2 romanGate() {
    return float2(min(1., ASPECT/ROMAN_AR), min(1., ROMAN_AR/ASPECT));
}

// Suspended limestone powder. Project cells in three depth planes instead
// of moving a screen-stationary sparkle pattern with the camera.
float romaDust(float2 p, float t, float drift) {
    float sum = 0.;
    [unroll] for (int i=0; i<3; ++i) {
        float j=i;
        float density=8.+9.*j;
        float2 q=p*density + float2((t*.137+drift*.8)*(1.+j*.3),t*.094)+j*57.;
        float2 cell=floor(q);
        float key=hash(cell+7.);
        float seed=hash(cell+31.);
        float2 turn=float2(.42,.29)*sin(float2(seed*31.+t*.53, key*26.+t*.73));
        float2 d=(frac(q)-.5-turn);
        float r=(.010+.018*key*key);
        float intensity=exp(-dot(d,d)/(r*r));
        float flicker=.57+.4*cos(t*1.63+258.*seed);
        sum+=intensity*flicker*smoothstep(.29,.71,key);
    }
    return sum;
}

// Travelling folds in a bias-cut silk band. The two narrow stitched
// selvages turn over together as the strip rolls through the light.
float3 redSilk(float u,float v,float t,float across,float tilt) {
    float crease=4.3*u+.36*sin(u*6.7-t*1.42);
    float s=3.7*v+crease;
    float pleat=sin(s)+.32*cos(s*2.63+u*2.-t*.54);
    float3 normal=normalize(float3(-tilt-.23*cos(crease),
                                  sin(across+.44*pleat), cos(across+.44*pleat)));
    float sheen=abs(dot(normal,normalize(float3(.34,-.60,.746))));
    float diffuse=.48+.33*normal.z-.19*normal.y+.09*pleat;
    float3 red=lerp(float3(.19,.025,.066),float3(.868,.105,.086),saturate(diffuse));
    red+=float3(.41,.194,.077)*pow(saturate(sheen),10.);
    red+=float3(.085,.043,.03)*sin(9.*v-3.*crease+.35*pleat);
    float selvedge=1.-smoothstep(.008,.032,abs(abs(v)-.888));
    red+=ochre*(.51*selvedge+.16*smoothstep(.951,1.,abs(v)));
    return red;
}

// Intersect the viewing ray (x,y,1) with the ruled cloth surface. The
// centreline has positive depth z. At each station along it, the cross
// section extends into the frame along (cos(twist),sin(twist)) in YZ.
// Signed v naturally exposes the reverse side when the silk turns over.
float3 flyingRibbon(float3 c, float2 p, float t, float span, float halfWidth, float noteX) {
    float u=p.x/span;
    [branch] if (u>=0. && u<=1.01) {
        float a=u*8.4-t*2.3+.46*sin(t*1.14);
        float b=u*16.2-t*3.35;
        float ripple=.81*sin(a)+.197*sin(b)+.082*cos(u*26.-4.1*t);
        float gust=.98+.14*sin(t*.7);
        float center=span*(.09*sin(u*PI)+u*(.118*gust*ripple-.082));
        float z=1.+.22*sin(u*5.2-t*1.3)-.21*u;
        float twist=.23+1.15*sin(.81*a+.17)+.54*sin(u*5.65-t*1.25);
        float st,ct; sincos(twist,st,ct);
        float width=halfWidth*(.44+.56*smoothstep(.0,.1,u))*(1.-.45*u);
        float denom=width*(ct-p.y*st);
        float v=(p.y-center)*z/(abs(denom)<.00001?.00001:denom);
        float hem=(abs(v)-1.)*abs(denom)/z;
        float tip=(u-1.+.053*(1.-abs(v))+.012*v)*span;
        float mask=edgeIn(max(hem,tip));
        float tilt=.278*cos(PI*u)+u*.74*cos(a);
        float3 tint=redSilk(u,v,t,twist,tilt);
        // Catch the note on the stitched edge as the silk rolls. Project
        // each ribbon separately so a glint stays attached to the cloth.
        float shimmer=sungBand(p.x-clamp(noteX,.07*span,.94*span),.086);
        float piping=exp(-abs(abs(v)-.888)*32.);
        tint+=ochre*shimmer*(.072+.23*ct*ct+.53*piping);
        float transmission=.235*abs(ct);
        float3 fabric=lerp(tint,c*float3(1.,.28,.18)+.45*tint,transmission);
        c=lerp(c,fabric,mask);
    }
    return c;
}

// A fluted column at the camera plane. The surface coordinate is the
// polar angle on a barrel, so the grooves compress on its silhouette.
float3 pillarPass(float3 c,float2 uv,float axis,float radius,float lift) {
    float x=scaled(uv-float2(axis,.5)).x;
    float w=radius*(1.+.085*(uv.y-.5));
    float d=abs(x)-w;
    float penumbra=max(1.8*PX,.0025);
    [branch] if (d<=penumbra) {
        float u=clamp(x/w,-.999,.999);
        float theta=asin(u)+.15*axis;
        float2 stone=float2(.081+.046*theta,.43+.48*(uv.y-.5)+lift);
        float3 body=plate0.SampleLevel(brush,stone,0).rgb;
        float flute=theta*24.;
        float ridges=.6+.145*sin(flute)+.29*smoothstep(.78,1.,cos(flute));
        float bounce=.058+.60*pow(saturate(.35+.665*u),4.);
        float3 side=lerp(float3(.051,.04,.085),body,.76)*ridges;
        side+=ochre*(bounce*(.53+.56*ridges)+.093*smoothstep(.85,1.,u));
        c=lerp(c,side,1.-smoothstep(-penumbra,penumbra,d));
    }
    return c;
}

// Deep arcade and close view of the sea share the same moving sun.
// Worn gold leaf on the floor and steps. Mortar remains dark between
// tesserae. Keep each facet fixed in the marble while the lens pushes in.
float goldLeaf(float2 ground,float beam) {
    float2 cell=ground*float2(93.,72.);
    cell.x+=.5*fmod(floor(cell.y),2.);
    float2 localUV=frac(cell);
    float facet=hash(floor(cell));
    float2 border=abs(localUV-.5);
    float fill=1.-smoothstep(.341,.49,max(border.x,border.y));
    float ridge=smoothstep(.25,.46,localUV.x*(1.-facet)+localUV.y*facet);
    return beam*fill*(.05+.41*ridge)*smoothstep(.48,.89,facet);
}
float3 romanArcade(float2 uv, bool closeView, float phase, float t) {
    float a=lerp(phase,smoothstep(0.,1.,phase),.66);
    float2 gate=romanGate();
    float zoom=closeView ? lerp(.407,.314,a) : lerp(.968,.836,a);
    float2 span=zoom*gate;
    float2 focus=closeView ? lerp(float2(.826,.495),float2(.864,.462),a)
                           : lerp(float2(.505,.502),float2(.55,.506),a);
    focus=clamp(focus,span*.5,1.-span*.5);
    float2 q=focus+(uv-.5)*span;
    // Depth on the mosaic vanishes at the distant arch. Near paving
    // travels further than the skyline during the tracking shot.
    float floorZ=smoothstep(.573,.955,q.y);
    q.x+=(a-.5)*floorZ*.021;
    float3 c=plate0.SampleLevel(brush,q,0).rgb;
    float2 sun=float2(.921,.384);
    float2 ray=(q-sun)*float2(ROMAN_AR,1.);
    float slant=ray.y+.42*ray.x+.054*sin(.48*t);
    float shaft=exp(-abs(slant)*6.)*smoothstep(.05,-.15,ray.x);
    float layer=noise(float2(71.*slant, .095*t));
    float gleam=exp(-8.*length(ray));
    c+=ochre*(.17*gleam+(.035+.126*layer)*shaft);
    float sea=smoothstep(.445,.452,q.y)*(1.-smoothstep(.55,.58,q.y))
             *smoothstep(.884,.91,q.x)*(1.-smoothstep(.954,.97,q.x));
    float flash=noise(float2(480.*q.x-3.*t,925.*q.y+t));
    c+=ochre*(sea*.28*smoothstep(.45,.91,flash)*exp(-75.*abs(q.x-sun.x)));
    float2 note=scaled(uv-syllable.xy);
    float bounce=sungBand(note.x+.54*note.y,.087);
    c+=ochre*bounce*(shaft*(.073+.15*layer)+floorZ*.155);
    float depth=max(q.y-.527,.037);
    float2 floorUV=float2((q.x-.497)/depth,.21/depth);
    float paving=goldLeaf(floorUV*.36,bounce*floorZ);
    c+=float3(1.,.734,.33)*paving;
    // A thinner secondary beam picks out the vault ribs around the voice.
    float rayEdge=exp(-abs(note.x+.54*note.y)*51.);
    c+=ochre*rayEdge*sungLight()*shaft*(.05+.16*layer);

    float2 origin=closeView ? float2(.115-.056*a,.598-.07*a)
                            : (float2(.195,.398)-focus)/span+.5;
    float2 r=scaled(uv-origin);
    float lengthScale=min(1.,ASPECT/1.36);
    float extent=(closeView ? 1.23 : .565)*lengthScale;
    // A loose, narrow second tail has a different period and load.
    float2 cue=scaled(syllable.xy-origin);
    c=flyingRibbon(c,rotate(r,-.24),t+.43,extent*.76,closeView?.046:.019,rotate(cue,-.24).x);
    c=flyingRibbon(c,r,t,extent,closeView?.126:.044,cue.x);
    if(closeView) c=pillarPass(c,uv,origin.x-.099/ASPECT,.152,.022*a);
    else {
        float knot=length(r*float2(1.,1.15));
        c=lerp(c,float3(.425,.055,.051)+.19*ochre*saturate(-r.y*61.),edgeIn(knot-.021));
        c=lerp(c,ochre*.97,edgeIn(knot-.008));
        c=pillarPass(c,uv,-.015-.122*a,.179,.017*a);
    }
    c+=ochre*(.285+.69*shaft+.35*gleam+.54*bounce)*romaDust(scaled(uv),t,4.8*a);
    return c;
}

// A beam crossing the steps. The illuminated area kinks over the treads
// and risers. Heights and perspective slopes refer to this particular flight.
float romanFolds(float2 q) {
    float2 x=q-float2(.60,.5);
    float d=q.y+.037*x.x;
    float fold=.0;
    [unroll] for(int j=0; j<5; ++j) {
        float y=.34+.92*(pow(1.102,float(j))-1.)*.46;
        float f=d-y;
        fold+=smoothstep(-.005,.004,f)*(1.-smoothstep(.014,.02,f));
    }
    float f=d-.684;
    fold+=smoothstep(-.003,.003,f)*(1.-smoothstep(.011,.016,f));
    f=d-.822;
    fold+=smoothstep(-.003,.003,f)*(1.-smoothstep(.021,.026,f));
    return fold;
}

// The gust dislodges a single dried laurel leaf. Its curved midrib is
// rigid, the blade rolls, and the shadow tightens as it nears the stone.
float3 laurel(float3 c,float2 q,float t) {
    float u=saturate((t-11.69)*.178);
    [branch] if (u>0. && u<1.) {
        float wave=11.*u;
        float2 fall=float2(.809-.298*u+.046*sin(wave),-.066+1.012*u+.043*cos(wave));
        float tilt=.82*sin(wave+.49)-.57;
        float2 p=rotate((q-fall)*float2(ROMAN_AR,1.),tilt);
        float span=.033+.006*sin(4.1*u);
        float turn=cos(16.*u+.85);
        float x=p.x/span;
        float h=span*(.095+.29*abs(turn))*saturate(1.-x*x);
        float arc=p.y+.003*(x*x-.3);
        float blade=max(abs(p.x)-span,abs(arc)-h);
        float2 shadow=p+rotate(float2(.035,-.048)*(1.-u),tilt);
        float s=length(shadow*float2(.47,1.));
        c*=1.-.46*u*smoothstep(.027,.001,s);
        float3 leaf=lerp(float3(.312,.114,.089),float3(.99,.57,.129),
                         saturate(.64+.36*turn+.18*sign(arc)));
        leaf+=ochre*(.30*exp(-1500.*abs(arc))+.36*exp(-1240.*abs(blade)));
        c=lerp(c,leaf,smoothstep(.001,-.001,blade));
    }
    return c;
}

// Five authored cuts, two physical locations on the same flight. As we
// approach the sunspot the beam axis becomes the optical axis, allowing
// a continuous match to the centre and diameter of the dome aperture.
float3 romanSteps(float2 uv, bool detail, float phase, float t) {
    float a=smoothstep(0.,1.,phase);
    float2 gate=romanGate();
    float2 axis=float2(.50,.47);
    float2 endSpot=float2(.587,.747);
    // Cut 2 -> 3 is one rack-in. Interpolate the two lenses before
    // projecting so the real stair edges and the pool of sun never double.
    float rack=detail ? 1. : (cinema.x==2. && cinema.z==3.?smoothstep(0.,1.,lens.x):0.);
    // Interpolate exposure, folds, leaf and dust on the same rack as the
    // geometry. In an automatic edit the two source clocks need not agree.
    if(!detail) t=lerp(t,lens.w,rack);
    float closeUp=detail ? a : smoothstep(0.,1.,cinema.w);
    float2 wide=gate*lerp(.885,.657,a);
    float2 narrow=gate*lerp(.374,.274,closeUp);
    float2 span=lerp(wide,narrow,rack);
    float2 focus=lerp(float2(.462,.49),float2(.518,.641),a);
    focus=clamp(focus,wide*axis,1.-wide*(1.-axis));
    float2 nearSpot=endSpot+float2(.018,-.006)*(1.-closeUp);
    float2 farSpot=lerp(float2(.761,.475),endSpot,smoothstep(.04,.943,phase));
    float2 spot=lerp(farSpot,nearSpot,rack);
    float2 center=lerp(focus,nearSpot+narrow*float2(-.051,.024)*(1.-closeUp),rack);
    float oval=lerp(1.44-.207*a,lerp(1.18,1.,closeUp),rack);
    float radius=lerp(.081-.027*a,.054,rack);
    float2 q=center+span*(uv-axis);
    float3 marbleCol=plate1.SampleLevel(brush,q,0).rgb;
    float2 radial=(q-spot)*float2(ROMAN_AR,oval);
    float crease=romanFolds(q)*(1.-smoothstep(15.5,18.5,t));
    radial+=float2(.014,.009)*crease;
    float rho=length(radial);
    float dist=rho-radius;
    float ring=exp(-abs(dist)*126.);
    float glow=exp(-abs(dist)*17.);
    float heat=smoothstep(11.3,15.,t);
    float lit=(1.-smoothstep(-.004,.004,dist))*heat;
    float spotlight=smoothstep(13.2,20.,t);
    // Progressively underexpose the stone as the aperture fills the lens.
    float d=dot(q,float2(.811,1.))-.97-.084*cos(t*.76);
    float shade=smoothstep(-.071,.037,d);
    float3 c=marbleCol*lerp(float3(.586,.636,.8),float3(1.035,1.,.972),shade);
    c*=lerp(float3(.96,.96,.97),float3(.36,.34,.48),spotlight);
    c+=ochre*(.087*glow+.202*ring)*heat;
    float3 bright=marbleCol*float3(.292,.369,.418)+float3(.838,.676,.451);
    c=lerp(c,bright*(1.-.135*crease),lit);
    float well=radial.x+.605*radial.y;
    float shaft=exp(-14.*abs(well))*(1.-smoothstep(-.03,.049,radial.y));
    float ray=noise(float2(94.*well,.209*t));
    c+=ochre*(.077+.137*ray)*shaft*heat;
    // Bounce off the polished tread, kink over each riser and catch the
    // near edge of the circular reflection in the detail shot.
    float2 note=scaled(uv-syllable.xy);
    float glint=sungBand(note.x+.37*note.y+.046*crease,.102);
    float side=dot(radial,scaled(syllable.xy-axis));
    float halo=ring*sungLight()*(.23+.44*smoothstep(-.006,.011,side));
    c+=ochre*(glint*(.07+.16*crease+.12*ray*shaft)+halo*heat);
    float2 stepUV=float2(q.x+.014*crease,q.y+.037*(q.x-.60));
    float tesserae=goldLeaf(stepUV*1.43,(glint*.82+halo)*saturate(.24+crease+glow));
    c+=float3(1.,.729,.30)*tesserae;
    c=laurel(c,q,t);
    c+=ochre*(.32+shaft*.81+glow*.55)*romaDust(scaled(uv),t,.47*t);
    return c;
}

float3 romanSky(float2 uv,float phase,float t) {
    // Ray/sphere intersection in a unit hemispherical vault. Raising the
    // camera under the opening changes the perspective between the oculus
    // and each successive ring of coffers. Constants measured on plate 2.
    float a=1.-pow(saturate(1.-phase),2.32);
    float height=lerp(.536,.066,a);
    float2 axis=float2(.50,.47);
    float2 p=scaled(uv-axis)*min(1.,ROMAN_AR/ASPECT);
    float2 dir=rotate(p,lerp(-.218,.008,a));
    float slope=dot(dir,dir);
    float hit=(sqrt(1.+slope*(1.-height*height))-height)/(1.+slope);
    float2 projected=dir*hit/(height+hit);
    float2 q=float2(.499,.482)+projected/float2(ROMAN_AR,1.);
    float3 c=plate2.SampleLevel(brush,q,0).rgb;
    float d=length(projected);
    float night=smoothstep(21.15,23.98,t);
    float rim=exp(-abs(d-.095)*33.);
    float3 white=float3(1.,.975,.817);
    // The same shaft can be traced from the round light on the stairs.
    // Multiple ribbons of soft shadow separate the sunbeams in the dust.
    float2 beam=rotate(p,-.61-.35*a+.027*cos(t*.78));
    float broad=beam.x/(1.+max(beam.y,0.)*.67);
    float shaft=exp(-abs(broad)*7.2)*smoothstep(-.083,.104,beam.y);
    float streaks=noise(float2(102.*broad,.254*t));
    float flame=exp(-d*5.1);
    float weight=(.56+.48*streaks)*shaft;
    c*=lerp(float3(.49,.521,.674),float3(.994,.958,.914),
            (.42+.58*night)*(.72+.28*smoothstep(-.27,.51,q.x)));
    c=lerp(c,white,1.-smoothstep(.091,.096,d));
    c+=ochre*(.273*flame+.102*rim+.318*weight);
    // A fan of reflected light picks out the coffers between the current
    // syllable and the oculus. Leave the centre of the opening clear.
    float2 note=scaled(syllable.xy-axis);
    float2 along=note/max(.01,length(note));
    float offset=dot(p,float2(-along.y,along.x));
    float fan=sungBand(offset,.045+.182*d)*smoothstep(.004,.165,dot(p,along));
    float rays=noise(float2(103.*offset/(.21+d),.203*t));
    c+=ochre*fan*(.066+.17*rays+.21*rim)*(.53+.47*c.r);
    float dust=romaDust(p,t,-7.3*a);
    c+=ochre*(.29+1.16*weight+.4*flame+.76*fan)*dust;
    return c;
}

float3 romanShot(float2 uv, int which, float phase, float t) {
    float3 c=0.;
    [branch] if(which<2) c=romanArcade(uv,which==1,phase,t);
    else if(which<4) c=romanSteps(uv,which==3,phase,t);
    else c=romanSky(uv,phase,t);
    return c;
}

float4 romanFilm(float4 pos) {
    float2 uv=(pos.xy-rect.xy)/rect.zw;
    int current=(int)cinema.x;
    int incoming=(int)cinema.z;
    float mixTime=lens.x;
    float t=lens.y;
    float2 p=scaled(uv-.5);
    float k=0.;
    float columnAxis=0.;
    float fold=0.,face=0.,glow=0.;
    [branch] if(mixTime>0.) {
        if(current==0) {
            // Hide the join behind a passing foreground pier.
            columnAxis=lerp(1.+.228/ASPECT,-.228/ASPECT,mixTime);
            k=step(columnAxis,uv.x);
        } else if(current==1) {
            // The trailing edge of the silk fills the lens.
            float bow=.146*sin(p.x*4.8-t*2.4)+.043*sin(p.x*9.-t*2.5);
            fold=p.y-.139*p.x-bow+lerp(-1.241,1.241,mixTime);
            face=1.-smoothstep(.242,.267,abs(fold));
            k=smoothstep(-.061,.064,fold);
        } else if(current==2 && incoming==3) {
            // The lens move in romanSteps already resolves both views.
            k=0.;
        } else if(current==2) {
            float sweep=lerp(-.3,1.74,smoothstep(0.,1.,mixTime))-uv.y-.44*uv.x;
            k=smoothstep(-.22,.22,sweep);
            glow=.13*exp(-abs(sweep)*13.)*sin(PI*mixTime);
        } else if(current==3) {
            float d=length(scaled(uv-float2(.50,.47)))*min(1.,ROMAN_AR/ASPECT);
            k=smoothstep(.235,.61,mixTime-.18*d);
        } else {
            // Open outwards from the oculus, including a return to the
            // portico or to an earlier phase of the dome itself.
            float d=length(scaled(uv-float2(.50,.47)))*min(1.,ROMAN_AR/ASPECT);
            float iris=lerp(-.28,1.34,smoothstep(0.,1.,mixTime))-d;
            k=smoothstep(-.24,.24,iris);
            glow=.19*exp(-abs(iris)*9.)*sin(PI*mixTime);
        }
    }
    float3 c=0.;
    // Both cameras run while the physical occluder crosses. Skip shading
    // any camera whose contribution is guaranteed to be invisible.
    [loop] for(int j=k>=1.?1:0; j<=(k>0.?1:0); ++j) {
        float3 view=romanShot(uv,j==0?current:incoming,j==0?cinema.y:cinema.w,
                              j==0?t:lens.w);
        c+=view*(j==0?1.-k:k);
    }
    c+=ochre*glow;
    if(mixTime>0. && current==0) c=pillarPass(c,uv,columnAxis,.205,.006*mixTime);
    if(face>0.) {
        float3 veil=redSilk(uv.x,fold/.267,t,1.1*sin(p.x*3.-t*2.),.421);
        c=lerp(c,veil*.91+.107*c*float3(1.,.33,.31),face);
    }
    if(current==3 && mixTime>0.) {
        float shine=sin(PI*mixTime);
        c+=ochre*.184*shine*exp(-2.*length(scaled(uv-float2(.5,.47))));
    }
    c*=1.-smoothstep(.34,1.25,length(p))*.274;
    // The ink switches behind the same physical edge as the scene. Never
    // assume a title lies to one side of the dome in a generated edit.
    float bed=readability(uv);
    float light=dot(c,float3(.26,.65,.09));
    float inkMix=current==2 && incoming==3 ? mixTime : k;
    float dark=lerp(step(.5,inks[3].r),incoming==1||incoming==3?1.:0.,
                    smoothstep(.36,.64,inkMix));
    float aperture=1.-smoothstep(.11,.22,length(scaled(uv-float2(.5,.47))));
    bed*=1.-aperture*lerp(current==4?1.:0.,incoming==4?1.:0.,k);
    c=lerp(c,float3(.997,.836,.648),dark*bed*(1.-smoothstep(.21,.79,light))*.66);
    c*=1.-(1.-dark)*bed*(.088+.39*smoothstep(.15,.75,light));
    c+=grain(uv)*(.012+.043*c);
    return pigment(pos,c);
}
#endif

float4 stage_ps(float4 pos:SV_Position):SV_Target {
#ifdef FORMA_CINEMA
    [branch] if(cinema.x>=0.) return romanFilm(pos);
#endif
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
