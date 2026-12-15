// Three short films. Inputs are transport time, shot phase and the current note.
// Coordinates are measured in viewport heights. Nothing is integrated frame-to-frame.
#define SHOT camera.x
#define PH motion.w
#define LENS inks[3].w
#define NEXT_SCENE inks[2].w
#define DRIVE saturate(HIT*.56+edit.z*.42+motion.y*.22)
float stroke(float d,float w) {return edgeIn(abs(d)-max(w,PX*.57));}
float softDot(float2 p,float pitch,float rad) {
    return saturate(.5+(rad-length(frac(rotate(p,.39)*pitch)-.5))/(pitch*PX));
}
float hills(float2 p) {
    return noise(p)*.55+noise(rotate(p,1.4)*2.19)*.26+noise(p*4.9)*.13+noise(p*10.2)*.06;
}
float angle01(float2 p) {return frac(atan2(p.y,p.x+1e-6)/TAU+.5);}
float reticle(float2 p,float size) {
    float2 q=abs(p);
    return stroke(min(q.x,q.y),.00078)*edgeIn(max(q.x,q.y)-size);
}

// I / Torn print. Scored cardboard, irregular radial cuts, a clipped iris.
float3 press(float2 uv, float pool) {
    float2 paper=scaled(uv);
    float3 red=lerp(float3(.97,.085,.032),BASE,.46);
    float3 navy=lerp(DARK,SPOT,.26);
    float3 cream=lerp(PAPER,float3(.975,.88,.684),.29);
    bool bright=(SHOT==0. || SHOT==2. || SHOT==5.);
    float3 stock=bright?cream:DARK;
    float3 neg=bright?DARK:cream;
    float2 mid=SHOT==0.?float2(.26,.51):SHOT==1.?float2(.695,.57):SHOT==2.?float2(.22,.64):
       SHOT==3.?float2(.5,.47):SHOT==4.?float2(.5,.5):float2(.70,.47);
    float2 p=scaled(uv-mid);
    float push=1.+.13*PH+.055*DRIVE+LENS*.122;
    p/=push;
    float r=length(p);
    float a=angle01(p);
    float tooth=hash(floor(paper*float2(200.,340.)));
    float3 c=stock;
    if(SHOT==4.) {
        // A held breath. Four torn corners stop just short of the silence.
        float2 b=rotate(p,-.19);
        float d=abs(b.x)+.5*abs(b.y);
        float crease=abs(b.y+.018*b.x)-.0009-.009*tooth;
        float drag=.026+.24*smoothstep(.8,1.,PH);
        c=lerp(c,red,edgeIn(crease)*smoothstep(.08,.29,r));
        c=lerp(c,red,edgeIn(.79-d+drag+.02*tooth));
        c=lerp(c,cream,stroke(d-.785-drag,.0013)*.87);
        c+=red*exp(-abs(b.y)*90.)*smoothstep(.3,.7,r)*.25;
    } else if(SHOT==1. || SHOT==2.) {
        // Die-cut vinyl rotates against offset paper. Narrow misregistered rims.
        float2 q=rotate(p, .34+PH*.21);
        float dist=abs(q.y+.04);
        float cut=dist-.169-.021*hills(q*30.);
        float dotInk=softDot(paper,99.,.38);
        c=lerp(c,red,edgeIn(cut)*(.58+.42*dotInk));
        float outer=SHOT==1.?.417:.57;
        float ph=angle01(q)-.096*PH;
        float d=r-outer;
        c=lerp(c,red,edgeIn(d-.046));
        c=lerp(c,neg,stroke(d-.066,.0017));
        c=lerp(c,navy,edgeIn(d));
        float grooves=stroke((frac(r*85.)-.5)/85.,.00059);
        float gleam=pow(abs(sin(ph*TAU+.4)),15.);
        c+=cream*(grooves*.22+.39)*gleam;
        c=lerp(c,red,edgeIn(r-.158));
        c=lerp(c,cream,edgeIn(r-.092));
        c=lerp(c,DARK,edgeIn(r-.012));
        c=lerp(c,cream,edgeIn(abs(frac(ph*40.)-.5)-.059)*stroke(d+.026,.014));
        float2 slice=rotate(p,-.43);
        float rip=abs(slice.y+slice.x*.06)-.033-hills(slice*float2(64.,5.))*.019;
        float2 f=frac(slice*float2(6,97))-.5;
        c=lerp(c,cream,edgeIn(rip)*.93);
        c=lerp(c,DARK,edgeIn(rip+.017)*(.74+.24*step(.26,f.y)));
        c=lerp(c,red,stroke(slice.y+slice.x*.06,.006));
    } else {
        // A many-layered lithograph, with a different silhouette in each ring.
        float q=a+PH*(SHOT==3.?-.059:.027);
        float i=floor(q*43.);
        float h=hash(float2(i,SEED));
        float f=frac(q*43.);
        float blade=abs(f-.48)-.035-.38*h*h;
        float end=.25+.95*hash(float2(4.,i));
        float t=softDot(paper,102.,.32);
        float2 b=rotate(p,.245);
        c=lerp(c,red,edgeIn(abs(b.y)-.19)*(.45+.55*t));
        float ring=SHOT==3.?.46:.344;
        c=lerp(c,red,edgeIn(r-ring));
        float rim=stroke(r-ring-.032,.0011)+stroke(r-ring-.085,.00075);
        c=lerp(c,neg,saturate(rim)*.89);
        float wedge=edgeIn(blade*r*.14)*edgeIn(r-end)*smoothstep(.07,.17,r);
        c=lerp(c,h<.48?red:neg,wedge);
        c=lerp(c,neg,stroke((f-.65)*r*.144,.00081)*step(.24,r)*step(.28,h));
        float n=SHOT==5.?13.:8.;
        float j=abs(frac((a-.13+.024*PH)*n)-.5);
        float petal=r*(.34+1.51*j);
        c=lerp(c,navy,edgeIn(petal-.208));
        c=lerp(c,red,edgeIn(petal-.181));
        // Almond-shaped aperture, blinking at an accent.
        b=rotate(p,.17-.18*PH);
        float lid=max(.09,.137-.026*DRIVE);
        float eye=abs(b.y)+1.42*b.x*b.x;
        c=lerp(c,DARK,edgeIn(eye-lid-.024));
        c=lerp(c,cream,edgeIn(eye-lid));
        if(eye<lid) {
            float iris=length(b-float2(.036*sin(4.1*PH),0));
            c=lerp(c,red,edgeIn(iris-.11));
            c=lerp(c,DARK,edgeIn(iris-.079));
            c=lerp(c,cream,edgeIn(length(b+float2(-.038,.029))-.018));
        }
        // Paper splinters. Project each splinter from a stable angular lane.
        float2 side=rotate(p,-.061*TIME);
        float lane=angle01(side)*34.;
        float z=hash(float2(52,floor(lane)));
        float reach=.38+frac(z+.49*PH)*.64;
        float2 spl=rotate(float2(r-reach,(frac(lane)-.5)*r*.19),.9*z);
        float tr=max(abs(spl.y)+.23*spl.x-.009,abs(spl.x)-.058*z);
        c=lerp(c,z<.55?red:neg,edgeIn(tr)*smoothstep(.38,.42,reach));
    }
    // Corner register lines, torn stock and overprint.
    float2 corners=abs(scaled(uv-.5))-float2(ASPECT*.467,.449);
    c=lerp(c,neg,reticle(corners,.016)*.83);
    float2 b=rotate(paper,.241);
    float streak=abs(frac(b.y*3.)-.52);
    c=lerp(c,red,stroke(streak-.015,.0018)*.49);
    c=lerp(c,stock,saturate(pool*.98));
    return c+(hills(paper*22.)-.48)*.072+grain(uv)*.117;
}


// II / Lunar tide. A curved terminator, an inclined debris plane and a ring shadow.
float glimmer(float2 uv, float scale, float chance) {
    float2 p=uv*scale;
    float2 id=floor(p);
    float h=hash(id);
    float2 k=(frac(p)-.5)+float2(hash(id+.3)-.5,hash(id+.41)-.5)*.67;
    float radius=.012+.043*h*h;
    float shine=.74+.26*sin(TIME*(.53+1.23*h)+h*160.);
    float core=edgeIn((length(k)-radius)/scale);
    return step(chance,h)*shine*(core+exp(-length(k)*10.)*.39);
}
float diffraction(float2 p) {
    p=abs(p);
    return .005/(.006+length(p))+exp(-p.x*340.-p.y*18.)*.85+exp(-p.y*530.-p.x*6.)*.67;
}
float3 orbitStudy(float2 uv,float pool,float scene,float progress) {
    float3 black=float3(.006,.016,.068);
    float3 ice=lerp(float3(.46,.92,1.),SPOT,.19);
    float3 blue=lerp(float3(.10,.22,.74),BASE,.27);
    float3 amber=float3(1.,.74,.42);
    float2 aim=scene==6.?float2(.702,.378):scene==7.?float2(.25,.67):
        scene==8.?float2(.743,.76):scene==9.?float2(.51,.422):float2(.244,.30);
    float rad=scene==6.?.234:scene==7.?.556:scene==8.?.737:scene==9.?.328:.147;
    float sweep=smoothstep(0.,1.,progress);
    float2 p=scaled(uv-aim)-float2(.035,-.037)*(sweep-.5);
    rad*=1.+(sweep-.5)*(scene==9.?-.41:.18);
    float2 v=scaled(uv-.5);
    float2 sky=rotate(v,-.42+.027*TIME);
    float2 neb=sky*float2(1.26,2.74)+float2(13.+SEED,5.-TIME*.021);
    float haze=hills(neb+hills(neb*1.4)*.56);
    float haze2=hills(neb*3.7+.08);
    float bow=.34+.7*exp(-abs(sky.y-.203)*5.);
    float3 c=black+blue*(.028+.87*pow(saturate(haze),2.8))*bow;
    c+=ice*.53*pow(saturate(haze*haze2*1.65),3.)*bow;
    c+=float3(.33,.13,.54)*pow(saturate(haze2),3.9)*.5;
    c+=ice*(glimmer(sky+3.,67.,.52)*.66+glimmer(sky+.006*TIME,21.,.77)*.99);
    float2 q=rotate(p,.34+.084*progress);
    float r=length(q),sd=r-rad;
    float tilt=.241+.058*sin(TIME*.31);
    float rr=length(q*float2(1.,1./tilt))/rad;
    float shade=exp(-max(0.,sd)*7.4);
    // Disc illuminated by a moving distant sun.
    float3 lightDir=normalize(float3(-.77,-.55,-.34+.35*sin(TIME*.43)));
    float2 normalXY=p/rad;
    float3 N=float3(normalXY,sqrt(saturate(1.-dot(normalXY,normalXY))));
    float sun=dot(N,lightDir);
    float pop=scene==9.?saturate(.05+1.25*progress):.006;
    float edgeLight=saturate(sun+.23);
    c+=blue*shade*(.41+edgeLight*.56);
    c+=ice*(.66*edgeLight+.26+.23*pop)*exp(-abs(sd)*94.);
    if(sd<.001) {
        float2 field=float2(normalXY.x+N.z*.5-.035*TIME, normalXY.y+.211*N.z);
        float ridges=hills(field*9.+.72*hills(field*4.));
        float fleck=hills(36.*field);
        float ripple=(.78+.34*ridges+.27*fleck);
        float3 surface=black*.66+blue*.121*ridges;
        surface+=lerp(blue,ice,edgeLight)*pow(saturate(sun),.81)*ripple*(scene==9.?.045:1.);
        surface+=ice*pow(1.-N.z,3.79)*(.135+edgeLight*.87+pop*.49);
        surface+=amber*pow(edgeLight,8.)*pow(1.-N.z,1.3)*.58;
        surface*=1.-.49*smoothstep(.16,.19,-q.y/rad)*smoothstep(-.43,-.29,q.y/rad);
        c=lerp(c,surface,edgeIn(sd));
    }
    // Let the near side of the debris ring occult the sphere.
    if(q.y>0. || sd>0.) {
        float slot=smoothstep(1.18,1.39,rr)*(1.-smoothstep(1.44,1.96,rr));
        float scratches=hash(floor(rr*186.)+.52);
        float ringGlow=(.113+.62*scratches*scratches)*slot*step(.022,abs(rr-1.559));
        float orbit=(stroke((rr-2.074)*rad*tilt,.00061)+.38*stroke((rr-2.21)*rad*tilt,.00047));
        c+=lerp(ice,amber,smoothstep(1.2,2.14,rr)*.77)*(ringGlow+.55*orbit);
    }
    float arg=.43*TIME+SEED*6.;
    float2 moon=rotate(float2(cos(arg),tilt*sin(arg))*2.074*rad,-.34-.084*progress);
    if(sin(arg)>0. || sd>=0.) {
        c=lerp(c,PAPER,edgeIn(length(p-moon)-.0083));
        c+=amber*diffraction(p-moon)*.92;
    }
    float theta=-2.74+progress*(scene==9.?2.46:.88);
    float2 focus=p-rad*float2(cos(theta),sin(theta));
    c+=diffraction(focus)*lerp(ice,amber,.41)*(.34+pop*.45);
    c+=ice*exp(-26.*length(focus))*.51;
    float2 trail=rotate(scaled(uv-float2(.76,.068)),-2.53);
    float track=.74*frac(TIME*.173+.18);
    c+=ice*stroke(trail.y,.0011)*exp(-9.*abs(trail.x-track))*step(trail.x,track);
    // The last shot tilts down over a scintillating waterline.
    if(scene==10. && uv.y>.705) {
        float d=uv.y-.705;
        float wave=noise(float2(uv.x*13./(d+.13),log(d+.039)*122.-TIME*1.4));
        float path=abs(uv.x-aim.x-.05*(wave-.5));
        c=black+blue*(.114+wave*.19)+ice*pow(wave,3.)*exp(-path*11.)*1.4;
        c+=ice*exp(-d*36.)*.52;
    }
    return lerp(c,black,pool*.81)+grain(uv)*.046;
}


// III / Electric express. An elevated road rolls around its vanishing point.
float3 skyline(float2 p,float3 c,float speed,float scale,float3 bld,float3 light,float id) {
    float2 q=p*scale;
    q.x+=TIME*speed;
    float k=floor(q.x);
    float2 f=float2(frac(q.x)-.5,q.y);
    float h=hash(float2(k,id));
    float tower=.26+2.9*h*h;
    float width=.35+.124*hash(float2(k,.5));
    float block=max(abs(f.x)-width,-f.y-tower);
    block=min(block,max(abs(f.x)-width*.63,-f.y-tower-.14));
    block=min(block,max(abs(f.x-.144)-.013,-f.y-tower-.5));
    float2 win=f*float2(7,11);
    float on=step(.73,hash(floor(win)+k));
    float lit=step(.27,frac(win.x))*step(.6,frac(win.y))*step(-tower+.07,f.y);
    float3 wall=bld+on*lit*light*(.32+.56*h);
    wall+=light*step(width-.047,f.x)*.48;
    c=lerp(c,wall,edgeIn(block/scale));
    float lamp=length(float2(f.x-.144,f.y+tower+.50))/scale;
    return c+float3(.97,.12,.018)*edgeIn(lamp-.00154)*(.6+.39*sin(TIME*4.+k));
}
float3 rapid(float2 uv,float pool) {
    float3 navy=float3(.013,.024,.104);
    float3 blue=lerp(float3(.012,.247,.98),BASE,.38);
    float3 lemon=lerp(float3(1.,.83,.061),SPOT,.36);
    float3 coral=float3(1.,.204,.092);
    float2 vp=SHOT==11.?float2(.705,.565):SHOT==12.?float2(.276,.518):
        SHOT==13.?float2(.593,.452):SHOT==14.?float2(.5,.5):float2(.636,.598);
    float2 p=scaled(uv-vp);
    float roll=(SHOT==11.?.07:SHOT==12.?-.20:SHOT==13.?.21*sin(TIME*1.16):0.)+.084*LENS;
    float2 q=rotate(p,roll);
    float dist=length(q);
    float drive=TIME*2.63+.15*PH;
    float3 c=navy;
    if(SHOT==12.) {
        // Accelerate upwards through a canyon of glass towers. Each face is
        // projected on the cuboid planes around a rotating sky opening.
        float2 van=scaled(uv-float2(.35+.071*PH,.469));
        float2 a=rotate(van,.53-.28*PH+.16*LENS);
        float edge=max(abs(a.x),abs(a.y));
        float nearPlane=max(.021,edge);
        float z=.26/nearPlane;
        float side=abs(a.x)>abs(a.y)?a.y:a.x;
        float u=side/nearPlane;
        float id=abs(a.x)>abs(a.y)?sign(a.x):sign(a.y)*3.;
        float seg=floor((u+1.)*3.);
        float seed=hash(float2(id,seg));
        float height=.116+.222*seed+.042*sin(seed*13.-TIME*.9);
        float3 sky=lerp(coral,lemon,exp(-length(van)*6.4));
        sky=lerp(sky,blue,smoothstep(.08,.39,edge));
        sky+=lemon*edgeIn(length(van)-.068)*.69;
        float speed=z+TIME*1.1;
        float2 panes=float2(u*21.,speed*13.);
        float glow=hash(floor(panes)+id);
        float win=step(.23,frac(panes.x))*step(.32,frac(panes.y));
        float3 tower=lerp(navy,blue,seed*.46);
        float rib=stroke((frac(u*3.)-.48)*edge,.0027);
        tower+=blue*win*(.11+.24*glow)+lemon*win*step(.87,glow)*.89;
        tower+=coral*rib*.95+blue*stroke((frac(u*12.)-.5)*edge,.0013)*.33;
        c=lerp(sky,tower,edgeIn(height-edge));
        c+=lemon*stroke(edge-height,.0024);
        c+=coral*exp(-abs(edge-height)*75.)*.34;
        c+=float3(1.,.38,.021)*diffraction(van)*.87;
        c=lerp(c,lemon,stroke((abs(u)-.948)*nearPlane,.002)*smoothstep(.21,.26,edge));
    } else if(SHOT==14.) {
        // Countdown. A bank of chevrons strides across the reverse field.
        float2 b=rotate(p,.24);
        float x=frac(3.66*(b.x-.43*abs(b.y)+TIME*.46));
        float cut=edgeIn(abs(x-.37)-.295);
        c=lerp(navy,blue,cut*.74);
        c=lerp(c,lemon,edgeIn(abs(b.y)-.131)*cut);
        c+=coral*stroke(b.y-.166,.0015);
    } else if(SHOT==13.) {
        // Interior. Stationary conduits and street lights on successive hoops.
        float2 d=abs(q);
        float wall=max(d.x*.78,d.y);
        float gauge=max(dot(d,float2(.53,.69)),wall);
        float z=.246/(gauge+.008);
        float speed=z+drive;
        float f=frac(speed);
        float a=angle01(q);
        float lamp=step(.35,frac(16.*a))*step(.12,f)*step(f,.828);
        c=lerp(navy,blue,.23+.37*f);
        c*=.56+.44*step(.114,frac(64.*a));
        float band=stroke((f-.22)*gauge/(z+.01),.003)*step(.047,gauge);
        c=lerp(c,blue,band);
        c=lerp(c,lemon,band*step(.475,hash(floor(speed)+.175)));
        float rail=abs(abs(q.y)-gauge*.642);
        c+=lemon*exp(-rail*57.)*(.45+.55*lamp)+coral*exp(-rail*146.)*.64;
        c=lerp(c,PAPER,stroke(rail,.0038));
        float lid=abs(abs(q.x)-gauge*.637);
        c=lerp(c,float3(.38,.94,1.),stroke(lid,.012)*step(.28,f)*step(f,.74));
        c+=blue*exp(-dist*7.)*.6+PAPER*exp(-dist*37.);
    } else {
        float altitude=saturate(-q.y*1.578);
        float3 sky=SHOT==15.?lerp(PAPER,float3(.13,.68,.91),sqrt(altitude)):
           lerp(lerp(coral,blue,smoothstep(.0,.36,altitude)),navy*.64,smoothstep(.29,1.03,altitude));
        float2 shaft=float2(q.x*.84+TIME*.133,q.y*14.);
        sky+=coral*.44*smoothstep(.59,.72,hills(shaft))*exp(-abs(q.y+.17)*6.);
        float sun=length(q+float2(0,.09))-.16;
        c=lerp(sky,lemon,edgeIn(sun));
        c+=lemon*.29*exp(-abs(sun)*17.);
        if(SHOT!=15.) {
            c=skyline(q,c,.51,13.,lerp(navy,blue,.54),coral,74.);
            c=skyline(q,c,1.14,8.3,navy,lemon,41.);
            c=skyline(q+float2(0.,-.076),c,2.13,14.,DARK,blue,19.);
        } else if(q.y>0.) {
            float f=noise(float2(q.x*8.,log(q.y+.03)*100.+TIME*2.));
            c=lerp(blue*.44,float3(.18,.82,.92),f);
            c+=lemon*exp(-abs(q.x)*10.)*smoothstep(.5,.8,f);
            c+=float3(.38,.94,1.)*exp(-q.y*122.);
        }
        float y=max(.009,q.y);
        float z=.185/y;
        float lane=q.x/y;
        if(q.y>.003 && abs(lane)<2.5 && SHOT!=15.) {
            float div=abs(frac(lane*.62+.5)-.5);
            float distanceToEdge=(2.5-abs(lane))*y;
            c=lerp(navy,blue,.32*exp(-abs(lane)*.54)+.063*noise(float2(lane*76.,z+drive)));
            float bars=step(.59,frac(z+drive))*stroke(div*y,.0048);
            c=lerp(c,lemon,bars);
            c=lerp(c,coral,stroke(distanceToEdge-.013,.010));
            c+=lemon*exp(-abs(distanceToEdge)*49.);
        }
        // Passing catenary wires. Adjacent poles travel at a greater rate.
        float u=frac((q.x+.21*q.y+TIME*1.33)*.66+.43);
        float pole=abs(u-.5);
        float wire=q.y+.447-.054*(1.-4.*pole*pole);
        float zmask=stroke(wire,.0022)+stroke(wire-.041,.0013);
        float post=max(pole-.007,max(-q.y-.55,q.y-.102));
        float arm=max(abs(q.y+.472)-.006,pole-.091);
        c=lerp(c,navy,saturate(zmask+edgeIn(min(post,arm)))*.87);
        if(SHOT==15.) c=lerp(c,navy,stroke(q.y-.256,.009));
        else c+=lemon*diffraction(q)*.78;
    }
    float lane=angle01(q)*157.;
    float h=hash(floor(lane)+3.);
    float dash=frac(dist*.89-drive*.49+h);
    float lineD=(frac(lane)-.5)*dist*.04;
    float light=stroke(lineD,.0013)*step(.74,h)*step(.64,dash)*smoothstep(.22,.91,dist);
    c=lerp(c,lemon,light*.85);
    float3 stock=SHOT==15.?PAPER:navy;
    return lerp(c,stock,pool*(SHOT==15.?.78:.933))+grain(uv)*.067;
}


// The same boundary is evaluated on both sides of the edit. No history buffer.
float3 splice(float3 c,float2 uv) {
    float2 v=scaled(uv-.5);
    float f=abs(edit.x);
    float mode=edit.y;
    float2 p=rotate(v,.32);
    float pitch=floor((p.y+1.)*29.);
    float grit=hash(floor(uv*float2(27.,480.)));
    float d;
    float3 dye=DARK,trim=BASE;
    if(mode==0.) {
        // Torn panels meet along the same torn edge and re-open in reverse.
        d=abs(p.x)-(.64*ASPECT+.21)*(1.-f)+.060*(2.*f-1.)+.054*(hash(pitch+.02)-.5)+.023*(grit-.5);
        dye=lerp(DARK,BASE,step(.0,p.x)*.91);
        trim=PAPER;
    }else if(mode==1.) {
        // A sharp iris opens from the centre of the outgoing glyph.
        d=max(abs(p.x)*.81,abs(p.y))-(1.-f)*(.74*ASPECT+.61)+.033*f;
        trim=SPOT;
        dye=lerp(DARK,BASE,.18*step(.62,frac(angle01(v)*15.)));
    }else if(mode==2.) {
        // Match an eclipse: the rim accelerates through the lens.
        float r=length(v);
        d=(f*(length(scaled(float2(.5,.5)))+.07)-.05)-r;
        dye=float3(.005,.011,.046)+float3(.13,.43,.92)*.72*exp(-abs(d)*39.);
        trim=float3(.74,.91,1.);
    }else if(mode==3.) {
        // A paper screen of alternating moving rails.
        float width=abs(frac(5.*p.y)-.5);
        d=f*.628-.057-width;
        dye=lerp(DARK,BASE,step(.25,width));
        trim=SPOT;
    }else{
        // Foreground mast runs across the train window from right to left.
        float head=edit.x>0.?p.x:-p.x;
        d=head+(f-.5)*(ASPECT+1.05);
        dye=DARK;
        trim=SPOT;
    }
    float fringe=stroke(d+.042,.0022);
    c=lerp(c,trim,fringe*.85);
    c=lerp(c,trim,edgeIn(-d-.017));
    return lerp(c,dye,edgeIn(-d));
}
float4 stage_ps(float4 pos:SV_Position):SV_Target {
    float2 uv=local(pos);
    float pool=readability(uv);
    float3 c;
    [branch] if(SHOT<6.) c=press(uv,pool);
    else if(SHOT<11.) {
        if(edit.y==5. && edit.x>0.) {
            // An actual nested scene, not a frozen grab. The entire old
            // world recedes into one point in the incoming planet's sky.
            float s=exp2(-5.6*edit.x);
            float2 v=(uv-.5)/s+.5;
            float2 fresh=(pos.xy-rect.xy)/rect.zw;
            if(NEXT_SCENE<0.) fresh.x=1.-fresh.x;
            c=orbitStudy(fresh,0.,abs(NEXT_SCENE),0.);
            float r=length(scaled(uv-.5));
            float boundary=(length(scaled(float2(.5,.5)))+.075)*s;
            if(r<boundary+.002 && edit.x<.999) {
                float3 prior=orbitStudy(v,readability(v),SHOT,PH);
                c=lerp(c,prior,edgeIn(r-boundary)*(1.-smoothstep(.82,.999,edit.x)));
            }
            c+=float3(.42,.72,.95)*exp(-abs(r-boundary)*85.)*.62*(1.-smoothstep(.72,.98,edit.x));
            return pigment(pos,c);
        }
        c=orbitStudy(uv,pool,SHOT,PH);
    }
    else c=rapid(uv,pool);
    if(syllable.w>.001) {
        float2 g=scaled(uv-syllable.xy);
        float em=max(.055,abs(syllable.z));
        float a=syllable.w;
        if(SHOT<6.) {
            float2 q=rotate(g,.43+.09*sign(syllable.z));
            float blade=abs(q.y)-.077*abs(q.x);
            float m=edgeIn(blade)*smoothstep(.57*em,1.26*em,length(g));
            c=lerp(c,BASE,m*a*(1.-pool)*.89);
            c=lerp(c,SPOT,stroke(blade-.022,.0015)*(1.-pool)*a);
        }else if(SHOT<11.) {
            float flare=diffraction(g-float2(.34,-.37)*em);
            c+=float3(.45,.79,.98)*a*(.42*flare+.081*exp(-length(g)*9.));
        }else {
            float s=abs(g.y-em*.44);
            c+=float3(.87,.56,.21)*a*exp(-s*258.-abs(g.x)*3.);
        }
    }
    if(abs(edit.x)>.0001) c=splice(c,(pos.xy-rect.xy)/rect.zw);
    return pigment(pos,c);
}
