// A two-ink celestial chart on the same infinite page as the type.
// Same four display-space inks as the GPUI type and its paper slips.
#define skyInk lerp(BASE,PAPER,.31)
#define gilt lerp(SPOT,PAPER,.24)

// One fleck per occupied cell. The position never drifts in page space.
float3 pinpoints(float2 page,float density,float px,float seed) {
    float2 q=page*density+seed;
    float2 id=floor(q);
    float key=hash(id+12.4);
    float2 offset=float2(hash(id),hash(id+57.9))-.5;
    float2 p=(frac(q)-.5-.77*offset)/density;
    float r=max(px*.55,(.00038+.00088*key*key));
    float sparkle=.82+.18*sin(1.14*TIME+key*127.);
    float weight=smoothstep(.54,.93,key)*sparkle;
    float d=dot(p,p)/(r*r);
    float ink=.52*exp2(-d)+.068*exp2(-d*.105);
    return lerp(skyInk,gilt,smoothstep(.24,.37,offset.x))*weight*ink;
}

// Fleeting fragments of an astrolabe. Broken arcs and their fine displaced
// second impression are anchored to the paper, not to the screen.
float3 meridians(float2 world,float px) {
    float2 tile=world/1.14+float2(.128,.277);
    float2 index=floor(tile);
    float seed=hash(index+6.4);
    float2 p=rotate(frac(tile)-.5,seed*TAU);
    float r=.218+.133*hash(index+17.2);
    float radius=length(p);
    float edge=radius-r;
    float unit=px/1.14;
    float width=max(.00051,unit*.67);
    float2 dir=p/max(radius,.0001);
    float arc=smoothstep(.34,.88,dir.x);
    arc*=smoothstep(.006,.027,abs(dir.y-.29));
    arc+=.63*smoothstep(.43,.91,-dir.x)*smoothstep(-.08,.27,dir.y);
    float strokeA=1.-smoothstep(width*.16,width*1.09,abs(edge));
    float strokeB=1.-smoothstep(width*.16,width*1.09,abs(edge+.0047));
    float3 ink=arc*(.102*strokeA*skyInk+.042*strokeB*gilt);
    // A small brass index with a hollow centre and an off-axis tick.
    float2 m=rotate(p-float2(r,0.),PI*.25);
    float size=.0045+.005*seed;
    float mark=abs(sdBox(m,size.xx))-.00048;
    float crosshair=sdBox(abs(m)-float2(.017,0.),float2(.0045,.00045));
    ink+=gilt*.39*(1.-smoothstep(-unit*.6,unit*.6,min(mark,crosshair)));
    float dotDist=length(p-r*float2(-.8,.6));
    ink+=skyInk*.56*(1.-smoothstep(.001-unit*.48,.001+unit*.68,dotDist));
    return ink*smoothstep(.14,.56,seed)*(1.-smoothstep(.003,.009,px));
}

// Short unequal wavefronts; the open side leaves room for the next letter.
float3 noteWake(float2 p,float em,float phase,float gain) {
    float d=length(p);
    float2 normal=p/max(d,PX);
    float travel=1.-(1.-phase)*(1.-phase);
    float start=em*.52+.012;
    float radius=start+travel*(.063+.56*em);
    float lag=.009+travel*(.021+.11*em);
    float2 delta=abs(float2(d-radius,d-radius+lag));
    float2 hair=1.-smoothstep(.04*PX,1.08*PX,delta);
    float forward=dot(normal,float2(.824,-.567));
    float aft=dot(normal,float2(-.923,.385));
    float a=smoothstep(.08,.87,forward)*smoothstep(.027,.17,abs(normal.y+.26));
    float b=smoothstep(.25,.93,aft)*smoothstep(.012,.11,abs(normal.y-.57));
    float fade=gain*(1.-smoothstep(.42,.98,phase))*smoothstep(0.,.11,phase);
    return fade*(skyInk*(.29*a+.11*b)*hair.x+gilt*(.085*a+.19*b)*hair.y);
}

// The large dial belongs to the held word, the small waves to each syllable.
// The two separations take their colours from the sleeve.
float2 starDial(float2 p, float em) {
    float r=.061+clamp(em,.044,.47)*.74;
    float d=length(p);
    float pixel=max(PX,.00087);
    float band=r+.009+r*.042;
    float2 v=rotate(p,-.21+.42*lens.y);
    float2 n=v/max(d,.00001);
    float span=smoothstep(-.55,-.25,n.x)*smoothstep(.05,.26,-n.y);
    float back=smoothstep(.41,.74,dot(n,float2(-.68,.733)));
    float2 edges=abs(float2(d-r,d-band));
    float2 lines=1.-smoothstep(.07*pixel,1.16*pixel,edges);
    float steel=(.43*span+.26*back)*lines.x;
    float fire=(.23*span+.39*back)*lines.y;
    // Five ticks to a division, with an unprinted interval by the seal.
    float turn=atan2(v.y,v.x+1e-7)/TAU;
    float pitch=TAU*band/120.;
    float minor=abs(frac(turn*120.+.5)-.5)*pitch;
    float major=abs(frac(turn*24.+.5)-.5)*pitch*5.;
    float tick=1.-smoothstep(.04*pixel,.91*pixel,minor);
    float index=1.-smoothstep(.07*pixel,1.3*pixel,major);
    float mark=smoothstep(band+.002,band+.002+PX,d);
    float h=.007+r*.022;
    float2 height=1.-smoothstep(-PX*.5,PX*.5,d-band-h*float2(1.,1.84));
    float openArc=smoothstep(.07,.15,abs(turn+.125));
    steel+=span*openArc*mark*(.33*tick*height.x+.34*index*height.y);

    // A travelling cutout moon interrupts the outer arc; a small star at
    // the opposite pole keeps its bearing as the camera moves to a new word.
    float2 moon=v-band*float2(.707107,-.707107);
    float size=.0095+.055*r;
    float orb=length(moon);
    float crescent=edgeIn(max(orb-size,size*.91-length(moon-size*float2(.64,-.26))));
    float halo=edgeIn(abs(orb-1.49*size)-pixel*.46);
    float2 star=abs(v+r*float2(.707107,-.707107));
    float shine=edgeIn((sqrt(star.x)+sqrt(star.y))*sqrt(size)-size);
    float hole=smoothstep(size*1.45,size*1.91,orb);
    fire=fire*hole+.84*crescent+.72*shine;
    steel=steel*hole+.42*halo;
    float2 pin=v+band*float2(.259,-.966);
    fire+=.81*edgeIn(length(pin)-.0039);
    return float2(steel,fire)*smoothstep(.001,.048,em);
}

// During rests the same dial opens into an orrery. All planet positions,
// eclipse shadows and wave fronts are functions of transport time.
float3 atlas(float2 p,float phase,float impact,float energy) {
    float2 centre=p-float2(.054*sin(.31*phase),.028*cos(.26*phase));
    float r=length(centre);
    float sun=.068+.013*energy+.004*impact;
    float rim=abs(r-sun);
    float3 ink=gilt*(.14*exp2(-r*9.)+.55*edgeIn(rim-.00085));
    float shade=length(centre-float2(.049*cos(.33*phase),-.011))-.063;
    ink+=lerp(SPOT,lerp(PAPER,gilt,.28),saturate(-centre.y*6.+.4))
        *edgeIn(max(r-sun,-shade))*.96;
    ink+=skyInk*.37*edgeIn(abs(r-sun-.009)-.00045);
    [unroll] for (int ring=0;ring<4;ring++) {
        float i=ring;
        float2 q=rotate(centre,.46-i*.185);
        q.y*=1.27+i*.19;
        float speed=(.46-i*.078)*phase+SEED*TAU+i*2.41;
        float2 orbit=float2(cos(speed),sin(speed));
        float a=.177+i*.144;
        float arc=abs(length(q)-a);
        float depth=.48+.46*orbit.y;
        float2 delta=q-orbit*a;
        delta.y/=1.27+i*.19;
        float d=length(delta);
        float radius=.007+i*.0035;
        float3 tint=lerp(gilt,skyInk,step(1.5,i));
        float trail=saturate(.5+.5*dot(q/max(length(q),.0001),orbit));
        ink+=tint*((.12+.47*trail)*edgeIn(arc-.00066)+(.75+.18*depth)*edgeIn(d-radius));
        ink+=tint*(.3*edgeIn(abs(d-1.53*radius)-.00051)+.14*exp2(-d*39.));
    }
    return ink;
}

float4 stage_ps(float4 pos:SV_Position):SV_Target {
    float2 uv=(pos.xy-rect.xy)/rect.zw;
    float zoom=max(.001,cinema.w);
    float2 view=rotate(scaled(uv-float2(.5,lens.w)),-lens.z);
    float2 world=view/zoom+cinema.yz;
    float2 farPage=view*rsqrt(zoom)+cinema.yz*.37;
    float px=PX/zoom;
    float haze=noise(farPage*1.48+.7)*.63+noise(farPage*3.6-13.1)*.37;
    float water=noise(world*float2(2.9,6.)+6.8);
    float paper=noise(world*float2(41.,78.));
    float3 c=DARK*(.44+.68*haze)+BASE*(.025+.16*haze*haze);
    c+=skyInk*(.037*water+.013*(paper-.5));
    c*=1.-.34*smoothstep(.27,1.17,length(view));
    float3 flecks=pinpoints(farPage,8.47,PX*rsqrt(zoom),14.7)*.70;
    flecks+=pinpoints(world,4.16,px,1.14);
    flecks+=meridians(world,px)*1.29;

    float em=clamp(abs(syllable.z),.035,.32);
    float gain=saturate(syllable.w);
    float2 p=rotate(scaled(uv-syllable.xy),-lens.z);
    float2 soft=p/float2(.206+em,.124+em);
    float2 warm=(p-float2(.18,.28)*em)/(.049+.39*em);
    float breath=.5+.5*sin(PI*saturate(lens.y));
    float focus=smoothstep(.001,.025,abs(syllable.z));
    c+=skyInk*exp2(-dot(soft,soft))*(.046*focus*breath+.056*gain);
    c+=gilt*exp2(-dot(warm,warm))*(.092*gain);
    flecks+=noteWake(p,em,saturate(lens.x),gain);

    float2 axis=rotate(scaled(uv-words.yz),-lens.z);
    float2 dial=starDial(axis,words.w);
    float rest=saturate(cinema.x);
    float pulse=saturate(.52*HIT+.48*edit.z);
    if (rest>.001) {
        float2 sky=rotate(view,-.07*sin(.21*TIME))/lerp(.76,1.,rest);
        flecks+=rest*atlas(sky,TIME,pulse,saturate(motion.y));
    }
    // The instrument, the held word and the passing note respond at
    // different radii. A silent transport contributes no motion here.
    dial*=1.+.26*pulse;
    c+=skyInk*(.041*motion.y+.042*pulse)*exp2(-dot(axis,axis)*7.);
    c+=lerp(BASE,SPOT,.23)*.105*exp2(-dot(view+float2(.28,.24),view+float2(.28,.24))*2.7)
        *(.36+.64*motion.w);
    // GPUI uses the very same straight cut for both impressions of a glyph.
    // The fine rule on the fold disappears at either edge of the page.
    float fold=abs(uv.x-words.x)*ASPECT;
    float spine=edgeIn(fold-PX*.73)*smoothstep(.0,.024,min(words.x,1.-words.x));
    if (uv.x < words.x) {
        float3 lineInk=lerp(DARK,BASE,.43);
        float3 accentInk=lerp(DARK,SPOT,.68);
        c=lerp(lerp(PAPER,BASE,.093),lerp(PAPER,1.,.59),haze);
        c+=.025*(water-.5)+.021*(paper-.5);
        c+=.043*PAPER*exp2(-dot(soft,soft))*focus;
        c=lerp(c,SPOT,.093*exp2(-dot(warm,warm))*gain);
        // Print the same sky in ink, preserving hue through the day fold.
        float density=max(flecks.r,max(flecks.g,flecks.b));
        c=lerp(c,DARK+flecks*.37,saturate(density*.95));
        c=lerp(c,lineInk,saturate(dial.x));
        c=lerp(c,accentInk,saturate(dial.y+.78*spine));
    } else {
        c+=flecks+skyInk*dial.x+gilt*(dial.y+.67*spine);
    }
    c+=grain(uv)*.032;
    return pigment(pos,c);
}
