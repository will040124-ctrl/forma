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
float4 stage_ps(float4 pos:SV_Position):SV_Target {
    float2 uv=local(pos);
    float ph=motion.w;
    float slam=.14*HIT+.06*motion.y;
    float3 c;
    float2 q=scaled(uv-.5);
    float k=camera.w;
    if(k<.5 || k>4.5) {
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
    c=lerp(c,SPOT,edgeIn(streak-.036*tooth)*step(.89,ph)*.8);
    c+=grain(uv)*.082;
    return pigment(pos,c);
}
