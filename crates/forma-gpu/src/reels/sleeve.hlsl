// 漏掉的一拍. The same paper edge runs through the groove, the bird's
// tail and the impression that remains on the sleeve.
float fibres(float2 p) {
    return .48*noise(p*float2(130,218))+.34*noise(rotate(p,.76)*float2(304,90))+
        .18*noise(p*37.)-.5;
}
float torn(float u) {
    return .023*(noise(float2(u*14,18))-.5)+.011*(noise(float2(u*43,9))-.5)
        +.006*(noise(float2(u*148,5))-.5)+.003*(noise(float2(u*390,12))-.5);
}
float paperTri(float2 p,float2 a,float2 b,float2 c) {
    float2 e=b-a, f=c-b, g=a-c;
    float side=sign(e.y*g.x-e.x*g.y);
    float d=side*dot(p-a,float2(e.y,-e.x))*rsqrt(dot(e,e)+1e-7);
    d=max(d,side*dot(p-b,float2(f.y,-f.x))*rsqrt(dot(f,f)+1e-7));
    return max(d,side*dot(p-c,float2(g.y,-g.x))*rsqrt(dot(g,g)+1e-7));
}
// Every wing has a shoulder, a knuckle and a swept tip. Vary the apparent
// span and depth independently as each banked bird crosses the lens.
float bird(float2 p,float beat,float bank) {
    float2 tail=float2(-.146,.085), chest=float2(.08,-.04);
    float d=paperTri(p,float2(-.18,.102),float2(.22,-.146),float2(.115,-.012));
    d=min(d,paperTri(p,float2(-.12,.065),float2(.155,-.173),float2(.231,-.133)));
    d=min(d,length((p-float2(.189,-.131))*float2(.85,1.))-.042);
    d=min(d,paperTri(p,float2(.17,-.168),float2(.304,-.169),float2(.198,-.112)));
    d=min(d,paperTri(p,float2(.079,-.064),float2(-.459,.174+bank*.035),float2(-.105,.074)));
    d=min(d,paperTri(p,float2(.107,-.053),float2(-.349,.335+bank*.043),float2(-.092,.024)));
    float lift=sin(beat);
    float2 elbow=float2(-.024-.035*lift,-.193-.03*bank);
    float2 tip=elbow+float2(-.275+.043*lift,-.193-.139*sin(beat-.58));
    d=min(d,paperTri(p,chest,elbow,float2(-.076,.04)));
    d=min(d,paperTri(p,chest,tip,elbow+float2(-.015,.12)));
    d=min(d,paperTri(p,chest,elbow,tip));
    d=min(d,paperTri(p,elbow,tip,elbow+float2(-.078,.088)));
    float2 turn=float2(.092+.032*bank,.095+.041*lift);
    float2 feather=turn+float2(-.194+.05*lift,.251+.103*sin(beat-.33));
    d=min(d,paperTri(p,chest,turn,float2(.141,-.082)));
    d=min(d,paperTri(p,chest,turn,float2(-.04,.056)));
    d=min(d,paperTri(p,feather,turn,float2(.012,.022)));
    d=min(d,paperTri(p,feather,turn,float2(.143,-.09)));
    return d;
}
float3 fly(float3 base,float2 p,float size,float angle,float beat,float3 color,float halftone) {
    float2 u=rotate(p,-angle)/size;
    [branch] if(max(abs(u.x),abs(u.y))<=.55) {
        float d=bird(u,beat,sin(beat*.48))*size;
        float2 grid=rotate(p,.52)*min(171.,.18/PX);
        float halfdot=length(frac(grid)-.5);
        float screenDot=saturate((.26-halfdot)*5.);
        float tooth=hash(floor(u*155.))-.5;
        float tone=saturate(.56*u.y-.21*u.x+.12+.18*noise(u*float2(48,32)));
        color=lerp(color,PAPER,halftone*screenDot*smoothstep(.045,.43,tone));
        color*=1+.06*tooth+.08*max(0.,u.x)-.14*max(0.,u.y);
        base=lerp(base,color,edgeIn(d+.0028*tooth));
    }
    return base;
}
float3 vinyl(float2 p,float t) {
    float r=length(p);
    float a=atan2(p.y,p.x+1e-6);
    float side=abs(cos(a+.85+.18*sin(t*1.83+SEED)));
    float groove=sin(891*r-.45*sin(5*a-t*4.))*sin(71.*r);
    float polish=pow(side,24)*.41+pow(side,129)*.45+pow(side,4)*.078;
    float track=.44+.24*groove+.25*hash(float2(floor(r*630.),22.));
    float3 c=DARK*.68+float3(.99,.96,.93)*(.012+polish)*(.24+track);
    c+=.043*groove+.11*step(.94,frac(r*9.4))*polish;
    c+=.27*edgeIn(abs(r-.487)-.0016);
    float2 label=rotate(p,t*-2.37);
    float3 stamp=lerp(BASE,SPOT,step(.048,label.y))*.72;
    stamp=lerp(stamp,PAPER,edgeIn(abs(r-.129)-.0015));
    c=lerp(c,stamp,edgeIn(r-.155));
    return lerp(c,DARK,edgeIn(r-.012));
}
float3 jacket(float2 uv,float t,float marked,float tone) {
    float slide=smoothstep(.08,1.74,t);
    float w=min(.757,ASPECT*.418);
    float x=.681+.024*marked;
    float2 u=scaled(uv-float2(x,.497));
    float theta=.162+.041*slide-.181*marked;
    float2 q=rotate(u,theta)/w;
    float2 record=q-float2(.225+.207*slide-.427*marked,.028);
    float3 base=lerp(DARK*.73,PAPER,tone);
    float d=sdBox(q,float2(.482,.498));
    float2 ground=(u-float2(-.26*w,.499*w))/w;
    float umbra=exp(-25*abs(ground.y-.019*ground.x))*smoothstep(.91,.35,abs(ground.x));
    base=lerp(base,DARK,.55*umbra*tone);
    float3 black=vinyl(record,t);
    float edge=length(record)-.493;
    base=lerp(base,black,edgeIn(edge*w));
    base*=1-.38*exp(-max(0.,d)*28.);
    float paper=fibres(q);
    float2 uv2=q;
    float r=length(uv2);
    float3 ink=lerp(BASE,SPOT,edgeIn((r-.355-.008*HIT)*w+paper*.002));
    if(marked>0.) {
        float2 a=rotate(uv2-float2(.046,-.01),-.032);
        float fleck=bird(a/.683,2.15,.1)*w*.683;
        ink=lerp(ink,PAPER,marked*edgeIn(fleck+paper*.0027));
        float tear=abs(a.y+.371*a.x+.018+torn(a.x)*.29);
        ink=lerp(ink,PAPER,marked*edgeIn((tear-.002)*w)*step(a.x,-.22));
    }
    // Screen-printed stock, rubbed corners, an old diagonal fold and a
    // bevel that picks up the softbox independently of the record.
    ink*=1.+.42*paper+.12*(noise(q*17.)-.5)+.16*(q.x-q.y);
    float wear=noise(q*91.)*.009+.027*smoothstep(.78,1.,abs(q.x)+abs(q.y));
    float scuff=(1-smoothstep(0.,wear,abs(d)))*(.68+.3*noise(q*65.));
    scuff+=.41*edgeIn(abs(q.x+q.y-.838+torn(q.y)*.17)*w-.0006);
    ink=lerp(ink,PAPER,saturate(scuff));
    return lerp(base,ink,edgeIn(d*w));
}

float3 grooveShot(float2 uv,float t,float2 rip) {
    float s=smoothstep(2.,3.81,t);
    float2 p=scaled(uv-float2(-.08+.28*s,.03-.33*s));
    float r=length(p);
    float a=atan2(p.y,p.x+1e-6);
    float cone=pow(saturate(abs(cos(a-.38-.22*s))),21);
    float track=.46+.31*sin(480*r+.43*sin(51*r))+.16*cos(58.*r);
    float2 grid=rotate(p,.47)*min(225.,.26/PX);
    float dotShape=length(frac(grid)-.5);
    float dotInk=saturate((.42*track-.37*dotShape)*6.);
    float3 field=lerp(DARK*.8,PAPER,(.13+cone*.83)*dotInk*edgeIn(r-.836));
    float q=rip.y+.83*s-.022;
    float3 scraps=SPOT*(.99+.35*fibres(p));
    float tear=q+.046*sin(rip.x*4.2)+torn(rip.x*1.85)*1.7;
    field=lerp(field,PAPER,edgeIn(-tear-.012));
    field=lerp(field,scraps,edgeIn(-tear));
    float black=smoothstep(3.43,3.73,t);
    return lerp(field,DARK*.68,black);
}

float3 flight(float3 field,float2 uv,float t,float2 rip) {
    float momentum=smoothstep(4.,5.87,t);
    float bank=smoothstep(5.36,6.78,t);
    float settle=smoothstep(7.58,9.03,t);
    float2 centre=scaled(uv-float2(.601+.071*momentum,.511));
    float sun=length(centre)-(.019+.316*momentum+.026*HIT)*min(1.,ASPECT*.8);
    float push=smoothstep(4.,4.44,t);
    float d=abs(rip.y)-push*1.41;
    field=lerp(field,lerp(BASE,SPOT,edgeIn(sun)),edgeIn(d)*smoothstep(0.,.031,push));
    float streak=abs(rip.y-.027*sin(rip.x*5.)*push);
    field=lerp(field,PAPER,edgeIn(streak-.002-.002*push-.023*momentum)*lerp(1.,step(rip.x,.06),push));
    if(bank>0.) {
        float sweep=bank*2.4+.58*rip.x-rip.y-.96;
        float edge=sweep+torn(rip.x)*2.;
        field=lerp(field,PAPER,smoothstep(-.04,.01,edge));
        [unroll] for(int i=0;i<4;i++) {
            float f=float(i);
            float tip=.5*bank+.185*cos(2.91*f)+.32-.57*settle;
            float y=rip.y-.195-.087*f-.021*sin(13*rip.x+.5*TIME+f);
            float b=abs(y)-(.034+.013*f)*saturate((tip-rip.x)*1.4);
            float tornEdge=b+torn(rip.x+f*.37);
            float3 strip=i==0 || i==2 ? SPOT : i==3 ? BASE : lerp(DARK,PAPER,noise(rip*float2(18,7)));
            field=lerp(field,strip,edgeIn(tornEdge)*step(rip.x,tip)*bank*(1.-settle));
        }
        [loop] for(int j=0;j<8;j++) {
            float id=float(j);
            float z=hash(float2(id+5,SEED));
            float2 origin=float2(lerp(.47,1.12,(id+1.)/9.)+.062*(t-7.)*(.56+z),
                .996-.704*(id+1.)/9.+.178*sin(id*23.+SEED)-.143*(t-7.));
            float2 at=scaled(uv-origin);
            field=fly(field,at,(.045+.37*z*z)*(1.-settle*.8),-.28+.41*z,t*6.52+id*3.,j==5?SPOT:DARK,.91);
        }
    }
    float2 head=scaled(uv-float2(.50+.064*momentum+.105*bank+.04*settle,.49+.015*momentum+.136*bank-.14*settle));
    float size=(.078+1.15*momentum+.44*sin(bank*PI)-.71*bank)*min(1.,ASPECT*.85);
    size=lerp(size,min(.757,ASPECT*.418)*.683,settle);
    float flap=2.04*sin(3.08*(t-4.))+.32;
    float3 color=lerp(PAPER,DARK,smoothstep(.46,.67,bank));
    return fly(field,head,size,lerp(-.12+.12*sin(t*2.),.02,settle),lerp(flap,2.15,settle),color,bank);
}
float4 stage_ps(float4 pos:SV_Position):SV_Target {
    float2 uv=local(pos);
    float t=camera.x;
    float2 p=scaled(uv-.5);
    float2 rip=rotate(p,.519);
    rip.y+=torn(rip.x);
    float3 c=DARK;
    float bright=0.;
    if(t<2.16) {
        float cut=smoothstep(1.68,2.16,t);
        c=jacket(uv,t,0.,0.);
        if(cut>0.) c=lerp(c,grooveShot(uv,t,rip),smoothstep(.0,.14,cut*1.34-1.05+uv.x-.09*uv.y));
    }else if(t<3.75) {
        c=grooveShot(uv,t,rip);
        c=lerp(c,PAPER,edgeIn(abs(rip.y)-.002)*smoothstep(3.44,3.75,t));
    }else if(t<4.) {
        // Six frames at 24 fps. The crease and lifted corner are motionless.
        c=lerp(DARK*.68,PAPER,edgeIn(abs(rip.y)-.002));
        c=fly(c,p,.083,.015,0.,PAPER,0.);
    }else if(t<9.16){
        c=flight(DARK*.68,uv,t,rip);
        bright=smoothstep(5.91,6.31,t);
        if(t>8.54) {
            float b=smoothstep(8.54,9.16,t);
            float edge=sdBox(scaled(uv-float2(.705,.497)),float2(.81,.87)*b);
            c=lerp(c,jacket(uv,9.16,1.,1.),max(edgeIn(edge),smoothstep(.71,1.,b)));
        }
    } else {
        float reset=smoothstep(11.46,12.,t);
        c=jacket(uv,lerp(t,0.,reset),1.-reset,1.-reset);
        bright=1.-reset;
    }
    float3 quiet=lerp(DARK,PAPER,bright);
    if(t>=2. && t<3.59) {
        // Preserve the printed paper behind the letters even when its spot
        // colour is brighter than the vinyl it replaces.
        quiet=lerp(SPOT*(.99+.35*fibres(p)),DARK,smoothstep(3.42,3.59,t));
    } else if(t>=4. && t<6.) quiet=BASE;
    c=lerp(c,quiet,readability(uv)*(t>=2. && t<3.59?.78:.62));
    if(syllable.w>.001) {
        // A second plate rolls through the paper at the note's angle.
        float2 reg=rotate(scaled(uv-syllable.xy),-.41);
        float radius=max(.065,syllable.z)*(.81+.46*(1.-syllable.w));
        float lineMask=edgeIn(abs(abs(reg.x)-radius)-.0025);
        float dotsMask=1.-smoothstep(.23,.29,length(frac(reg*min(76.,rect.w*.15))-.5));
        float band=edgeIn(abs(reg.x-radius-.067)-.053);
        float plate=syllable.w*(1.-readability(uv));
        c=lerp(c,SPOT,plate*(lineMask*.9+dotsMask*band*.66));
    }
    c+=grain(uv)*.117+fibres(p)*(.034+.049*bright);
    return pigment(pos,c);
}
