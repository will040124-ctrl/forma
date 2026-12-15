// 破格. A folded star, a cut across the sheet and the space left by the cut.
// No texture inputs. Grid, ink scatter, radial creases and dots stay registered
// to the paper as the camera moves between the six compositions.
float dots(float2 p,float pitch,float value) {
    float2 cell=frac(rotate(p,.452)*pitch)-.5;
    return saturate((value-length(cell))/(PX*pitch)+.5);
}
float3 offsets(float3 c, float2 p, float k){
    float t=TIME*.19+SEED*7;
    float2 z=rotate(p,.53+.12*sin(t));
    float w=abs(z.y-.052*sin(4*z.x+t));
    float f=(1-smoothstep(.0,.002+PX,w))*step(.17,abs(z.x));
    c=lerp(c,SPOT,f*.82);
    float grainy=hash(floor(z*float2(6,139)));
    float lineMask=step(.89,grainy)*step(.19,abs(z.y))*step(abs(z.y),.52);
    return lerp(c,SPOT,.35*k*lineMask);
}

// Sector edges meet continuously. Two slopes in every facet give a sharp
// folded ridge and a long reflected blade. Streaks have a fixed angular ID.
float3 impact(float2 p,float phase,float reverse,float3 ground){
    p=rotate(p,-.27+.26*phase+.12*sin(TIME*1.4+SEED));
    p.x*=.88;
    float r=max(length(p),.0003);
    float ang=atan2(p.y,p.x+1e-7)/TAU+.5;
    float z=ang*19;
    float id=floor(z);
    float q=hash(float2(id,SEED));
    float tip=.12+.64*pow(q,2.0);
    tip+=.35*pow(abs(cos(ang*TAU+.16)),20);
    float u=frac(z),ridge=.23+.45*hash(float2(id,23.8));
    float f=saturate(min(u/ridge,(1-u)/(1-ridge)));
    float extent=.073+tip*f*f;
    float3 field=ground;
    float sp=ang*229;
    float rand=hash(float2(floor(sp),SEED*22.));
    float rad=.19+rand*.54-.12*phase;
    float rays=saturate((.19-abs(frac(sp)-.5))*r*TAU/(229*PX)+.18)
              *smoothstep(rad,rad+.13,r)*step(.28,rand)*smoothstep(.62,.26,rand)
              *smoothstep(.94,.49,r);
    field=lerp(field,DARK,rays*.67);
    float arc=abs(r-.344-.036*cos(ang*TAU*2+.5));
    field=lerp(field,SPOT,edgeIn(arc-.0016)*.9);
    float penumbra=smoothstep(.091,-.023,r-extent);
    field=lerp(field,BASE,penumbra*dots(p,min(168.,.19/PX),.23));
    float3 folded=lerp(BASE,DARK,step(ridge,u));
    folded=lerp(folded,SPOT,step(.77,q)*step(.65,f)*step(u,ridge)*.92);
    folded=lerp(folded,DARK,.24*smoothstep(.55,.06,r));
    field=lerp(field,folded,edgeIn(r-extent));
    float needle=abs(u-ridge)*r*TAU/19;
    field=lerp(field,lerp(DARK,SPOT,step(.5,q)),edgeIn(needle-.001)*step(r,tip*1.36));
    float2 knife=rotate(p,.045+reverse*.41);
    float scar=abs(knife.y+.015*sin(knife.x*6.6));
    float thin=abs(knife.y-.037+.14*knife.x);
    field=lerp(field,DARK,edgeIn(scar-.007*max(0,1-abs(knife.x)))*.94);
    field=lerp(field,BASE,edgeIn(thin-.0014));
    // Flecks detach at the same velocity as the broader planes.
    float3 dust=lerp(DARK,SPOT,step(.46,rand));
    float trail=frac(phase*.8+rand);
    float part=abs(r-.26-.56*trail);
    float size=.0006+.0065*pow(rand,4);
    float width=(abs(frac(sp)-.5)*TAU/229)*r;
    field=lerp(field,dust,edgeIn(width*.84+part*.23-size)*smoothstep(.98,.63,trail));
    return offsets(field,p,.48);
}

float3 shear(float2 p,float phase) {
    p=rotate(p,.48+.052*sin(TIME*1.5));
    float x=p.x+.21-.35*phase;
    float y=p.y-.017*sin(x*4.2+TIME*2.);
    float d=y+.05*x;
    float3 c=lerp(DARK,BASE,edgeIn(abs(d)-.13+.15*x));
    float2 cell=float2(floor((x+TIME*1.1)*2.3),floor(d*165));
    float stripe=hash(cell);
    float rule=abs(frac(d*165)-.5);
    c=lerp(c,SPOT,step(.82,stripe)*edgeIn(rule*.006-.0015)*smoothstep(.42,.22,abs(d)));
    float side=d+.185-.085*x;
    c=lerp(c,PAPER,edgeIn(abs(side)-.032)*dots(p,min(161.,.18/PX),.38));
    float k=abs(y-.055+.126*x);
    c=lerp(c,PAPER,edgeIn(k-.004)*.97);
    c=lerp(c,SPOT,edgeIn(abs(y-.14+.12*x)-.024+.034*x));
    float2 q=rotate(p+float2(.245,.05),-.89);
    float2 tip=q-float2(.14,0);
    float core=abs(tip.y)-.075+.056*tip.x;
    c=lerp(c,DARK,edgeIn(core));
    c=lerp(c,BASE,edgeIn(abs(tip.y+.08)-.0025));
    c=lerp(c,PAPER,edgeIn(abs(tip.y-.02)-.009+.011*tip.x));
    return c;
}

float3 transit(float2 p,float phase){
    // The 1/z spacing is a sequence of offset hoops in camera space.
    float2 q=rotate(p,-.32+.38*phase);
    q.y*=1.31;
    float r=max(.014,length(q));
    float a=atan2(q.y,q.x+1e-7);
    float depth=2.35/r+phase*2.8;
    float j=floor(depth);
    float fade=smoothstep(.23,.67,r);
    float width=.24+.145*cos(2*a+j*1.8);
    float f=frac(depth), blade=step(.28,cos(a*3.5-j*2.2-.7*phase));
    float3 c=DARK;
    float ring=edgeIn((abs(f-.47)-width)*r*r/2.35);
    float3 hue=lerp(BASE,SPOT,step(.55,cos(j*1.21)));
    c=lerp(c,hue,fade*ring*(.49+.51*blade));
    c=lerp(c,PAPER,edgeIn((abs(f-.063)-.011)*r*r/2.35)*fade*.88);
    float rake=abs(frac(57.*a/TAU+.27*phase)-.5)*r;
    c=lerp(c,PAPER,edgeIn(rake*.11-.0011)*step(.43,cos(8*a))*fade);
    return c;
}
float3 eclipse(float2 p,float phase){
    float3 c=BASE;
    float r=length(p);
    float radius=.368+.017*sin(phase*4.);
    float a=atan2(p.y,p.x+1e-7);
    float outside=smoothstep(.37,.51,r);
    float halo=dots(p,min(144.,.16/PX),.41*smoothstep(.54,.31,r));
    float3 disk=lerp(PAPER,DARK,smoothstep(.082,.27,max(BASE.r,max(BASE.g,BASE.b))));
    c=lerp(c,disk,halo*.86);
    c=lerp(c,disk,edgeIn(r-radius));
    float w=.14+.07*sin(a*3.+phase*3.);
    float etch=abs(frac((r+.034*p.y)*72.)-.5)/72.;
    c=lerp(c,lerp(PAPER,DARK,step(.5,disk.r)),.45*edgeIn(etch-.001)*smoothstep(-.16,.28,p.x-p.y)*step(r,radius));
    float2 z=rotate(p,.55-.13*phase);
    float2 u=z*float2(1.,3.84);
    float band=length(u);
    float b=abs(band-.535);
    float front=saturate(step(0.,z.y)+outside);
    c=lerp(c,SPOT,front*edgeIn(b-.024));
    c=lerp(c,PAPER,front*edgeIn(abs(band-.58)-.004));
    float2 bolt=rotate(p,-.81+.085*phase);
    c=lerp(c,PAPER,edgeIn(abs(bolt.x)-.004)*step(.06,abs(bolt.y)));
    c=lerp(c,DARK,edgeIn(abs(bolt.x+.047)-.0014));
    return c;
}
// One solar plate seen three times. The reflected half is printed through
// a screen, so its spacing stays stable while the sun rises through the rule.
#define PULSE edit.z
// MAD has its own shot-local phase. Its spare clock slot identifies the
// whole-song visual family (1 solar, 2 orbital, 3 fractured, 4 tidal).
#define FAMILY camera.x
float3 morning(float2 uv, float ph, float shot){
    bool first=shot<6.5;
    bool cut=shot>6.5 && shot<7.5;
    float life=smoothstep(0.,.92,ph);
    float slam=smoothstep(.16,.26,ph);
    float ground=first?.597:(cut?.484:.735);
    float cx=first?.714:(cut?.50:.55);
    float2 p=scaled(uv-float2(cx,ground));
    float turn=cut?.213*(1.-.45*sin(saturate(ph/.26)*PI)):0.;
    p=rotate(p,turn);
    float side=step(0.,p.y);
    float radius=first?.208+.036*life:(cut?.59+.185*slam:.485+.058*life);
    radius+=PULSE*(cut?.036:.007);
    float drop=first?.145-.13*life:(cut?.008:.086-.217*life);
    float2 q=p-float2((1.-2.*side)*(cut?(.115+.08*PULSE)*slam:0.),drop);
    float r=length(q);
    float edge=r-radius;
    float3 sky=first?DARK:(cut?BASE:PAPER);
    float3 disk=cut?DARK:BASE;
    float3 rule=shot>7.5?DARK:PAPER;
    float3 c=sky;
    float pitch=max(PX*4.,first?.016:.021);
    float stripe=abs(frac(p.y/pitch)-.5)*pitch;
    float density=(first?.73:.88)*saturate(1.-p.y/radius*(first?1.:1.43));
    float reflection=edgeIn(stripe-.5*density*pitch);
    float solid=cut?1.:lerp(1.,reflection,side);
    c=lerp(c,disk,solid*edgeIn(edge));
    // Engraved concentric lines and solar dial.
    float spacing=first?.041:(cut?.012:.015);
    float ring=abs(frac(edge/spacing)-.5)*spacing;
    float band=step(0.,edge)*smoothstep(first?.38:.071,.0,edge);
    c=lerp(c,disk,(cut?1.:1.-side)*band*edgeIn(ring-.0011)*.81);
    if(first){
        float ticks=abs(frac(atan2(q.y,q.x+1e-7)*29.)-.5)*r/29.;
        float etch=step(.012,edge)*step(edge,.04+.035*motion.y+.081*PULSE)*(1.-side);
        c=lerp(c,disk,etch*edgeIn(ticks-.00096));
        c=lerp(c,PAPER,step(p.y,-.209)*step(-.47,p.y)*edgeIn(abs(p.x)-.0007)*.62);
        c=lerp(c,PAPER,edgeIn(length(p-float2(0.,-.47))-.005));
    }else if(cut){
        float teeth=abs(frac(p.y*83.)-.5)/83.;
        float rail=step(.18,abs(p.y))*step(abs(p.y),.345);
        c=lerp(c,DARK,step(.0,edge)*rail*edgeIn(teeth-.0037));
        c=lerp(c,BASE,edgeIn(abs(abs(p.y)-.018)-.0032));
    }else{
        float shine=edgeIn(abs(frac(p.y*92.)-.5)/92.-.0012);
        c=lerp(c,PAPER,shine*smoothstep(-.123,-.002,p.y)*(1.-side));
        c=lerp(c,DARK,.55*edgeIn(abs(p.y-.012)-.001));
    }
    c=lerp(c,rule,edgeIn(abs(p.y)-(cut?.005:.0015)));
    // Protect the lyric block, particularly on a dark or greyscale cover.
    // The concentric printing ring expands with the attack envelope.
    float signalRing=abs(edge-.035-.093*(1.-PULSE));
    c=lerp(c,disk,edgeIn(signalRing-.002)*PULSE*(1.-side));
    float pool=readability(uv);
    if(first) pool=saturate(pool*1.4);
    float3 ink=first||cut?DARK:PAPER;
    float luma=dot(BASE,float3(.21,.72,.07));
    float veil=first?.78:(cut?.86:.12+.66*smoothstep(.62,.19,luma));
    return lerp(c,ink,pool*veil);
}

// The train line turns into a dial. Its carriage moves from one margin to
// the other in a single shot. The engraved arcs disappear into the last rest.
float3 passage(float2 uv,float ph) {
    float life=smoothstep(.02,.28,ph)*(1.-smoothstep(.74,.99,ph));
    float x=lerp(.16,.84,smoothstep(0.,1.,ph));
    float2 p=scaled(uv-float2(x,.597));
    float r=length(p);
    float angle=atan2(p.y,p.x+1e-7);
    float a=motion.y;
    float radius=.062+life*(.127+.093*a)+.018*PULSE;
    float3 tint=lerp(BASE,SPOT,.36);
    float3 c=DARK;
    float rail=edgeIn(abs(p.y)-.0011);
    c=lerp(c,tint,rail*.89);
    float2 v=rotate(p,.53*TIME+.83*SEED);
    float sweep=smoothstep(-.42,.62,v.x/(r+.001));
    float pitch=.017;
    float ring=abs(frac((r-radius)/pitch)-.5)*pitch;
    float halo=step(radius,r)*smoothstep(.18,0.,r-radius);
    c=lerp(c,tint,life*halo*edgeIn(ring-.00085)*(.14+.64*sweep));
    float tick=abs(frac(angle*120./TAU)-.5)*TAU*r/120.;
    float ticks=edgeIn(tick-.001)*step(radius+.009,r)*step(r,radius+.019+.064*PULSE+.032*sweep);
    c=lerp(c,SPOT,ticks*life*.94);
    float reflection=edgeIn(abs(frac(p.y/.012)-.5)*.012-.0025);
    float shade=lerp(1.,reflection,step(0.,p.y));
    float disk=edgeIn(r-radius);
    c=lerp(c,BASE,disk*shade*life*(.4+.6*sweep));
    c=lerp(c,SPOT,edgeIn(abs(r-radius)-.0016)*life);
    float arm=edgeIn(segment(p,0.,float2(0.,-radius-.091))-.00087);
    c=lerp(c,PAPER,arm*life*.58);
    c=lerp(c,PAPER,edgeIn(r-.004-.005*PULSE));
    return lerp(c,DARK,readability(uv)*.91);
}

// A small astronomical print: the orbiting lights disappear behind the
// sphere on the far half, and one passes in front on each close orbit.
float3 orbital(float2 uv,float2 centre,float ph,float k,float3 paper,float3 key){
    bool first=abs(k-6.)<.5, crash=abs(k-7.)<.5, end=k>7.5;
    float2 p=scaled(uv-centre);
    float life=smoothstep(0.,.96,ph);
    float size=first?.85:(crash?1.7+.42*life:(end?1.12+.24*life:1.06));
    p/=size+.043*PULSE;
    float r=length(p);
    float3 c=paper;
    float2 sky=uv*float2(ASPECT,1.)*18.;
    float2 cell=floor(sky);
    float salt=hash(cell);
    float2 star=frac(sky)-.2-.6*float2(salt,hash(cell+7.));
    float flare=.42+.33*sin(TIME*1.2+salt*73.)+.2*PULSE;
    float crossRay=min(abs(star.x),abs(star.y))+.13*length(star);
    c=lerp(c,key,step(.66,salt)*flare*edgeIn((crossRay-.026)*.055));
    float radius=(crash?.256:.154)+.022*motion.y+.014*PULSE;
    float ball=edgeIn(r-radius);
    float3 enamel=abs(k-3.)<.5?DARK:BASE;
    float2 globe=rotate(p,-.37);
    float cap=sqrt(saturate(1.-r*r/(radius*radius)));
    float lit=saturate(.5+.39*cap-.65*globe.x/radius);
    float engraving=abs(frac((globe.y+.036*cap)*118.)-.5)/118.;
    float3 planet=lerp(enamel,SPOT,.84*lit*lit);
    planet=lerp(planet,paper,(1.-lit)*edgeIn(engraving-.0026));
    c=lerp(c,planet,ball);
    c=lerp(c,key,.84*edgeIn(abs(r-radius-.008)-.00078));
    float tilt=(crash?.64:(end?.08:.32))+.075*sin(TIME*.35+SEED*4.);
    [unroll] for(int j=0;j<5;j++){
        float n=float(j);
        float a=.29+.076*n;
        float b=a*(.265+.053*n);
        float2 v=rotate(p,tilt-.076*n+life*.103);
        float2 u=v/float2(a,b);
        float phase=(.68-.095*n)*TIME+SEED*TAU+2.31*n;
        float2 body=float2(a*cos(phase),b*sin(phase));
        float trail=frac((phase-atan2(u.y,u.x+1e-7))/TAU);
        float distance=abs(length(u)-1.)*b;
        float w=.0007+.0025*(1.-smoothstep(.0,.27,trail));
        float visible=1.-ball*step(v.y,0.);
        float3 ink=j==2?enamel:key;
        float arc=edgeIn(distance-w)*visible;
        c=lerp(c,ink,arc*(.48+.51*step(trail,.25)));
        float bead=length(v-body);
        float dotRadius=.005+.002*n+(j==2?.012+.013*PULSE:0.);
        c=lerp(c,paper,visible*edgeIn(bead-dotRadius-.003));
        c=lerp(c,j==2?SPOT:ink,visible*edgeIn(bead-dotRadius));
    }
    float2 axis=rotate(p,-.43+SEED*.18);
    float scope=edgeIn(abs(axis.x)-.0008)*step(radius+.014,r)*step(r,.54);
    c=lerp(c,key,scope*.67);
    return c;
}

// A stack of printed sheets. A single fault slips a different distance
// on each sheet. The last return aligns them into a fan of negative space.
float3 rift(float2 uv,float2 centre,float ph,float k,float3 paper,float3 key){
    bool last=k>7.5, crash=abs(k-7.)<.5;
    float stretch=crash?1.5:1.;
    float tilt=last?lerp(.49,.055,smoothstep(0.,.92,ph)):(crash?.213:.32+.13*sin(SEED*13.+k));
    float2 v=rotate(scaled(uv-centre),tilt);
    float side=sign(v.y);
    float strength=(.047+.076*motion.y+.045*PULSE+.031*HIT)*stretch;
    float shift=strength*side*(last?1.-ph:1.);
    float2 p=float2(v.x+shift,v.y);
    float3 field=abs(k-3.)<.5?DARK:BASE;
    float3 c=paper;
    float2 b=rotate(p,-.53);
    float grid=edgeIn(abs(frac(b.x*93.)-.5)/93.-.0014);
    float wash=edgeIn(abs(b.y+.023)-.134)*edgeIn(abs(p.x)-.69)*grid;
    c=lerp(c,field,wash*.63);
    float t=p.x+.11*sin(TIME*.83+SEED)+.12*(ph-.5);
    float width=crash?.092:(last?.058:.043);
    float index=floor(t/width);
    float rand=hash(float2(index+31.,SEED));
    float lane=(frac(t/width)-.5)*width;
    float taper=saturate(1.-abs(t)*1.52/stretch);
    float lengthOfFold=(.14+.46*rand+.18*motion.y)*taper+.039*PULSE;
    float y=abs(p.y+.32*lane+.15*t);
    float mask=edgeIn(abs(lane)-width*.47)*edgeIn(y-lengthOfFold)*step(.01,taper);
    float3 dye=lerp(field,key,step(.77,rand));
    dye=lerp(dye,SPOT,step(.58,rand)*step(rand,.68));
    dye=lerp(dye,paper,.52*step(.25,rand)*step(rand,.36)*grid);
    c=lerp(c,dye,mask);
    float blade=abs(v.y)-.083+.057*abs(v.x);
    c=lerp(c,field,edgeIn(blade));
    float etch=edgeIn(abs(frac(v.y*138.)-.5)/138.-.0013);
    c=lerp(c,key,etch*edgeIn(blade+.01)*step(0.,p.x));
    c=lerp(c,paper,edgeIn(abs(v.y)-.009));
    c=lerp(c,key,edgeIn(abs(v.y)-.0022));
    float2 knife=rotate(p,-.81);
    c=lerp(c,key,edgeIn(abs(knife.y-.08)-.008)*step(-.36,knife.x)*step(knife.x,.63));
    c=lerp(c,SPOT,edgeIn(abs(knife.y-.104)-.0019));
    return c;
}

// Parametric guilloche. Parallel contours rise, bunch up and pass through
// each other in perspective. There is no scrolling image or noise texture.
float3 tide(float2 uv,float2 centre,float ph,float k,float3 paper,float3 key){
    bool crash=abs(k-7.)<.5, last=k>7.5;
    float2 p=scaled(uv-centre);
    float t=TIME*.59+TAU*SEED;
    float height=(.11+.108*motion.y+.026*PULSE)*(crash?1.65:(last?1.17:.93));
    float3 field=abs(k-3.)<.5?key:BASE;
    float3 c=paper;
    float2 q=rotate(p,crash?.213:(last?.0:.092));
    float swell=height*(.94*cos(q.x*4.3+t)+.36*sin(q.x*8.2-t*1.33));
    float crest=height*(sin(q.x*3.8-t*.81)+.24*cos(q.x*13.+t));
    float lift=last?.21*smoothstep(.0,.93,ph):.0;
    float rim=length(q+float2(0.,.052+lift));
    float disk=(last?.303:.189)+.025*motion.y;
    float hatch=edgeIn(abs(frac(q.y*117.)-.5)/117.-.0014);
    c=lerp(c,SPOT,edgeIn(rim-disk)*(.23+.76*hatch));
    c=lerp(c,field,edgeIn(abs(rim-disk-.014)-.0018));
    [unroll] for(int j=0;j<3;j++){
        float n=float(j);
        float base=(n-1.)*.163+.059;
        float root=base+lerp(swell,crest,n*.5);
        float lip=q.y-root;
        float range=.145+.092*(1.+cos(q.x*4.1+1.83*n+t*.56));
        float u=lip/range;
        float pitch=range/26.;
        float contour=abs(frac(u*26.)-.5)*pitch;
        float gain=saturate(1.-u);
        float fill=edgeIn(contour-pitch*(.36*gain+.064));
        float3 stroke=j==0?key:(j==1?field:lerp(key,field,.55));
        c=lerp(c,paper,edgeIn(-lip)*gain*.86);
        c=lerp(c,stroke,step(.0,lip)*fill*smoothstep(1.,.65,u));
        c=lerp(c,stroke,edgeIn(abs(lip+.005)-.002));
    }
    return c;
}

float3 variation(float2 uv,float ph,float k,float3 paper){
    float2 centre=float2(.73,.49);
    if(abs(k-1.)<.5 || abs(k-5.)<.5) centre.x=.24;
    if(abs(k-2.)<.5 || k>6.5) centre.x=.50;
    if(k>7.5) centre=float2(.55,.735-.15*smoothstep(.0,.96,ph));
    if(abs(k-6.)<.5) centre=float2(.714,.547);
    bool rest=abs(k-4.)<.5;
    if(rest){
        // Keep the musical identity through the intro, rests and bridges.
        // Collapse toward the horizon, but retain enough shape between words.
        centre=float2(lerp(.23,.77,smoothstep(0.,1.,ph)),.597);
        float breath=smoothstep(.0,.24,ph)*(1.-smoothstep(.81,1.,ph));
        float scale=.32+.23*breath+.16*motion.y;
        if(FAMILY>3.5) scale=.57+.38*breath;
        uv=centre+(uv-centre)/scale;
    }
    bool light=k<.5 || abs(k-5.)<.5 || k>7.5;
    float3 key=light?DARK:PAPER;
    float3 c;
    if(FAMILY<2.5) c=orbital(uv,centre,ph,k,paper,key);
    else if(FAMILY<3.5) c=rift(uv,centre,ph,k,paper,key);
    else c=tide(uv,centre,ph,k,paper,key);
    if(rest){
        float rail=edgeIn(abs(uv.y-.597)-.0016);
        c=lerp(DARK,c,.65+.26*motion.y);
        c=lerp(c,SPOT,rail*.64);
    }
    return c;
}

// A matched cut shares the same centre and drawing on either side of
// time zero. No preceding framebuffer or accumulated velocity is needed.
float3 transition(float3 c,float2 uv,float tooth) {
    float a=abs(edit.x);
    float target=edit.y;
    float distanceToEdge;
    float3 field=DARK;
    float3 trim=BASE;
    float seam=0.;
    float opening=1.025-1.05*a;
    if(target>7.5){
        // The line opens at the point where the final sun will rise.
        float2 p=scaled(uv-float2(.55,.735));
        float r=length(p);
        float outer=length(scaled(float2(.55,.735)));
        if(FAMILY>1.5 && FAMILY<2.5){
            float2 orbit=rotate(p,.18)*float2(1.,1.9);
            r=length(orbit);
            outer=length(float2(.55*ASPECT+.14,1.9*(.735+.10*ASPECT)));
        }else if(FAMILY>2.5 && FAMILY<3.5){
            r=abs(p.y+.32*p.x)+.074*abs(p.x);
            outer=.735+.22*ASPECT;
        }else if(FAMILY>3.5){
            r=abs(p.y-.112*sin(p.x*5.4));
            outer=.86;
        }
        distanceToEdge=r/outer-opening;
        float ring=edgeIn(abs(r-.485)-.00125);
        field=lerp(DARK,BASE,ring*.88);
        seam=edgeIn(abs(p.y)-.0012);
        trim=SPOT;
    }else if(target>6.5){
        // Two opposed sheets shear along the exact slant of the second refrain.
        float2 p=rotate(scaled(uv-float2(.5,.484)),.213);
        distanceToEdge=abs(p.y)/(.52+.108*ASPECT)-opening;
        float bars=edgeIn(abs(abs(p.y)-.019)-.0023);
        field=lerp(DARK,BASE,bars);
        seam=edgeIn(abs(p.y)-.004);
        trim=lerp(BASE,SPOT,step(0.,p.y));
    }else if(target>5.5 || abs(target-4.)<.5){
        // The same rule survives the cut into the horizon or the bridge.
        float rule=uv.y-.597;
        if(FAMILY>3.5) rule+=.063*sin((uv.x-.714)*ASPECT*5.6);
        if(FAMILY>2.5 && FAMILY<3.5) rule+=.24*(uv.x-.714);
        distanceToEdge=abs(rule)/.78-opening;
        seam=edgeIn(abs(rule)-.0014);
        field=lerp(DARK,BASE,edgeIn(length(scaled(uv-float2(.714,.597)))-.006));
    }else{
        float d=uv.x+.21*uv.y;
        distanceToEdge=1.28*a-(edit.x>0.?d:1.21-d)-.018*tooth;
    }
    field=lerp(field,target>5.5?PAPER:BASE,seam*.91);
    float rim=.007+.014*tooth;
    float3 cover=lerp(trim,field,edgeIn(rim-distanceToEdge));
    return lerp(c,cover,edgeIn(-distanceToEdge));
}

// Secondary marks are restricted to quiet beats and specific plates.
// They use the same ink swatches as the primary design.
float3 details(float3 c,float2 uv,float k,float ph,float3 paper){
    float breath=smoothstep(.025,.21,ph)*(1.-smoothstep(.78,.97,ph));
    float2 p=scaled(uv);
    float opacity=breath*(1.-saturate(readability(uv)*1.55));
    float3 etched=k>7.5?DARK:PAPER;
    if(FAMILY<1.5 && (k==6. || k==8.)){
        // A perforated city ends at the horizon on the opposite shore.
        float h=k>7.5?.735:.597;
        float x=(p.x-.042*ph)*49.;
        float id=floor(x);
        float v=hash(float2(SEED,id));
        float towers=pow(saturate(abs(uv.x-(k>7.5?.55:.714))*1.81),1.36);
        float skyline=h-(.025+.077*v*v)*towers;
        float mask=step(skyline,uv.y)*step(uv.y,h)*step(.08,frac(x));
        float lights=step(.74,frac(x*3.))*step(.68,frac(uv.y*115.));
        c=lerp(c,lerp(etched,SPOT,lights),.53*mask*opacity);
        float2 flock=p-float2(ASPECT*(.43+.39*ph),h-.245);
        if(abs(flock.x)<.31 && abs(flock.y)<.19){
            [unroll] for(int j=0;j<5;j++){
                float2 z=flock+float2(.047*j,.034*sin(float(j)*2.15)+.019*j);
                float width=.012+.003*sin(j+SEED);
                float u=abs(z.x)/width;
                float wing=z.y+u*width*(.43+.48*sin(TIME*4.+j)-.48*u);
                c=lerp(c,etched,step(u,1.)*edgeIn(abs(wing)-.0018+.0013*u)*opacity);
            }
        }
    }else if(FAMILY==2. && k>=4.) {
        // A single meteor crosses the negative space above the planet.
        float a=frac(TIME*.113+SEED*.72);
        float2 head=float2(ASPECT*(1.26-1.82*a),-.022+.517*a);
        float2 q=rotate(p-head,atan2(.517,1.82*ASPECT));
        float tail=exp(-abs(q.y)*733.-abs(q.x)*8.)*step(0.,q.x);
        float sparkle=min(abs(q.x),abs(q.y))+.096*length(q);
        c=lerp(c,etched,opacity*saturate(tail+edgeIn(sparkle-.0023)));
    }else if(FAMILY==3. && (k==7. || k==1. || k==2.)){
        float y=min(uv.y,1.-uv.y);
        float sprocket=sdBox(float2((frac((p.x+.147*TIME)*14.)-.5)/14.,y-.043),float2(.013,.007))-.0027;
        c=lerp(c,SPOT,opacity*edgeIn(sprocket)*.82);
        float2 row=float2(p.x-.21*uv.y,uv.y)*29.;
        float key=hash(floor(row)+SEED);
        float2 drop=frac(row)-.5;
        float ink=edgeIn((length(drop)-.24*key*key-.055*PULSE)/29.);
        c=lerp(c,BASE,ink*step(.935,key)*opacity*.94);
    }else if(FAMILY==4. && k>=4.) {
        // Twin wings close toward the thorax; a butterfly glides past the crests.
        float2 z=p-float2((.1+.79*ph)*ASPECT,.245+.046*sin(TIME*2.18));
        if(length(z)<.095){
            z=rotate(z,-.28+.19*cos(TIME*1.4));
            float open=.29+.71*abs(sin(8.*TIME+SEED));
            z.x=abs(z.x)/open;
            float front=length((z-float2(.023,-.011))*float2(.81,1.23))-.019;
            float lower=length((z-float2(.015,.009))*float2(.92,1.12))-.014;
            float mask=edgeIn(min(min(front,lower),length(z*float2(5.6,1.))-.016));
            c=lerp(c,lerp(etched,SPOT,.36),mask*opacity);
        }
    }
    return c;
}
// The sung character is the vanishing point. Leave a clear counterform
// around the face even on a very high-contrast sleeve.
float3 strike(float3 c,float2 uv,float k) {
    float2 p=scaled(uv-syllable.xy);
    float em=max(.043,abs(syllable.z));
    float r=length(p);
    float strength=syllable.w*(1.-.92*readability(uv))*smoothstep(.43*em,.83*em,r);
    float thin=max(.00088,.82*PX);
    if(k==6.) {
        float y=abs(p.y-.56*em);
        float score=edgeIn(y-thin)*smoothstep(.32*em,.61*em,abs(p.x));
        float arc=edgeIn(abs(r-em*1.24)-thin)*step(.0,-p.x);
        return lerp(c,SPOT,strength*max(score,.68*arc));
    }
    if(k==8.) {
        float orbit=em*(1.61-.52*syllable.w);
        float rings=edgeIn(min(abs(r-orbit),abs(r-orbit-.035))-thin);
        float2 sun=rotate(p,.44);
        float ray=edgeIn(abs(sun.y)-thin*1.14)*smoothstep(orbit,orbit+.013,r);
        return lerp(c,BASE,.76*strength*max(rings,ray));
    }
    if(syllable.z<0.) {
        // A held light opens a second disc in the cut, anticipating daylight.
        float orbit=em*(.98+.38*(1.-syllable.w));
        float d=abs(r-orbit);
        float screenInk=dots(scaled(uv),min(90.,rect.w*.15),.28);
        float radial=edgeIn(d-.102*em);
        float key=edgeIn(min(abs(d-.14*em),abs(d-.19*em))-thin);
        float2 spoke=rotate(p,.38);
        key=max(key,edgeIn(abs(spoke.x)-thin)*step(orbit,r));
        float halo=syllable.w*(1.-.71*readability(uv));
        c=lerp(c,BASE,radial*halo*(.62+.38*screenInk));
        return lerp(c,SPOT,key*halo);
    }
    float force=k==7.?1.:.57;
    float2 a=rotate(p,k==7.?.52:-.31);
    float blade=abs(a.y-.056*a.x)-abs(a.x)*(.08+.115*force)-.022*em;
    float edge=edgeIn(blade);
    float trim=edgeIn(abs(blade-.028)-thin*1.4);
    float spoke=edgeIn(abs(a.y+.31*a.x)-thin);
    float screenInk=dots(scaled(uv),min(96.,rect.w*.16),.315);
    float3 paper=lerp(SPOT,BASE,step(0.,a.x)*.67);
    paper=lerp(paper,PAPER,screenInk*.43*smoothstep(.2,.58,r));
    c=lerp(c,paper,edge*strength*force);
    return lerp(c,SPOT,max(spoke*.77,trim)*strength);
}
float4 stage_ps(float4 pos:SV_Position):SV_Target {
    float2 uv=local(pos);
    float ph=motion.w;
    float slam=.14*HIT+.06*motion.y+.083*PULSE;
    float3 c;
    float2 q=scaled(uv-.5);
    float k=camera.w;
    bool light=k<.5 || (k>4.5 && k<5.5) || k>7.5;
    float3 paper=light?PAPER:(abs(k-3.)<.5?BASE:DARK);
    if(FAMILY>1.5){
        c=variation(uv,ph,k,paper);
        c=lerp(c,paper,saturate(readability(uv)*1.04)*.91);
    }else if(k>5.5) {
        c=morning(uv,ph,k);
    } else if(k<.5 || k>4.5) {
        float rev=step(4.5,k);
        float2 p=scaled(uv-float2(lerp(.736,.24,rev),.482+.072*sin(ph*3.7+rev)));
        p/=1.+slam+.26*ph;
        c=impact(p,ph,rev,PAPER);
        c=lerp(c,PAPER,readability(uv)*.78);
    } else if(k<1.5){
        c=shear((q+float2(.2,-.033))/(1.+slam),ph);
        c=lerp(c,DARK,readability(uv)*.87);
    } else if(k<2.5){
        c=transit(q/(1.+slam),ph);
        c=lerp(c,DARK,readability(uv)*.86);
    } else if(k<3.5){
        c=eclipse(scaled(uv-float2(.749,.481))/(1.+slam),ph);
        c=lerp(c,BASE,readability(uv)*.88);
    } else if(edit.y>=0.){
        c=passage(uv,ph);
    } else {
        float x=q.x;
        float z=exp(-abs(x-.54+ph)*8.);
        float y=.017-.024*x+.092*z*sin(80*x+TIME*8.)*(.6+slam*2.);
        float d=abs(q.y-y);
        c=lerp(DARK,BASE,edgeIn(d-.0017));
        c=lerp(c,SPOT,edgeIn(d-.013)*z*.67);
        c=lerp(c,DARK,readability(uv)*.85);
    }
    // A single print dragged across the frame at the end of a line, never
    // a full-screen flash. Reduced motion keeps the plate completely still.
    float sweep=ph*12.-10.5;
    float streak=abs(uv.x+.32*uv.y-sweep);
    float tooth=hash(floor(uv*float2(7,272)));
    if(k<5.5 && edit.y<0.) c=lerp(c,SPOT,edgeIn(streak-.036*tooth)*step(.89,ph)*.8);
    if(edit.y>=0.) c=details(c,uv,k,ph,paper);
    if(syllable.w>.001 && k!=4.) c=strike(c,uv,k);
    if(edit.w>0.){
        float rule=edgeIn(abs(q.y-.097)-.0012);
        float3 still=lerp(paper,SPOT,rule*.52*(1.-readability(uv)));
        c=lerp(c,still,smoothstep(0.,1.,edit.w));
    }
    if(abs(edit.x)>.0001){
        c=transition(c,uv,tooth);
        // Keep a light lyric on a dark ground, and vice versa, while
        // crossing the edge. This never changes the lyric onset.
        float3 veil=paper;
        float guard=readability(uv);
        if(light && edit.x<0.){
            // A tighter edge follows the line when dark type first arrives.
            float2 safe=abs(scaled(uv-words.xy))-scaled(words.zw);
            guard*=1.-smoothstep(.008,.092,max(safe.x,safe.y));
        }
        c=lerp(c,veil,guard*smoothstep(.0,.40,abs(edit.x))*.9);
    }
    c+=grain(uv)*.082;
    return pigment(pos,c);
}
