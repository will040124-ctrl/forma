// 海风电车 / Sea breeze. No textures. Coordinates are measured in screen
// heights. camera.x is whole-track progress, camera.y is the absolute clock.
// Motion is evaluated from time, including all moving foreground layers.
#define DAY camera.x
#define BEAT edit.z
#define SHOT camera.w
#define PHASE motion.w
static const float3 navy=float3(.039,.078,.176);
static const float3 sunlit=float3(1.,.962,.765);

float block(float2 z,float2 b){return edgeIn(sdBox(z,b));}
float stroke(float d,float width){return edgeIn(abs(d)-max(PX*.44,width));}
float distNoise(float2 p){
    return noise(p)*.54+noise(p*2.08+46.)*.26+noise(p*4.39-19.)*.134+noise(p*9.5)*.066;
}
float cloudBoundary(float2 p,float lift) {
    // The anvil, cauliflower towers and foreshortened outlying wisps.
    float core=length((p+float2(.00,.242))*float2(.86,1.28))-.213;
    core=min(core,length((p+float2(.097,.365))*float2(1.03,.9))-.137);
    core=min(core,length((p+float2(-.072,.457))*float2(1.14,.96))-.119);
    core=min(core,length((p+float2(-.216,.246))*float2(.73,.88))-.14);
    core=min(core,length((p+float2(.26,.192))*float2(1.,1.21))-.117);
    core=min(core,length((p+float2(.05,.111))*float2(.55,1.25))-.202);
    core=min(core,length((p+float2(.11,.049))*float2(.25,1.4))-.143);
    float2 cell=p*float2(12.,14.)+float2(17.+SEED*9.,lift);
    float billow=distNoise(cell)+.036*noise(cell*19.);
    return core+(.51-billow)*.211;
}
float3 cloudscape(float3 c,float2 p,float sunset,float dusk,float back) {
    float2 u=p+float2(.017*sin(TIME*.21+8.*SEED),.011*sin(TIME*.11));
    float3 shade=lerp(float3(.455,.705,.976),float3(.56,.378,.61),sunset);
    float3 top=lerp(float3(.997,1.,1.),float3(1.,.811,.595),sunset);
    shade=lerp(shade,float3(.164,.17,.375),dusk);
    top=lerp(top,float3(.99,.455,.435),dusk);
    float d=cloudBoundary(u,.053*TIME);
    if(d<.046) {
        float2 b=u*float2(11.,12.);
        float detail=distNoise(b+float2(-.65,.43+TIME*.024));
        float depth=cloudBoundary(u+float2(.028,-.039),TIME*.053);
        float light=saturate(.38+2.5*(detail-.52)-u.x*.65-u.y*.57+7.*(depth-d));
        float3 wool=lerp(shade,top,.09+.17*light);
        wool=lerp(wool,lerp(shade,top,.53),smoothstep(.32,.38,light));
        wool=lerp(wool,lerp(shade,top,.82),smoothstep(.54,.58,light));
        wool=lerp(wool,top,smoothstep(.68,.74,light));
        wool=lerp(wool,top,saturate(.92+20.*d)*smoothstep(-.018,.02,depth));
        wool+=float3(.21,.11,.028)*sunset*exp(-abs(d)*125.);
        wool=lerp(wool,c,.13*back+.26*smoothstep(-.098,.048,u.y));
        c=lerp(c,wool,smoothstep(.0018,-.001,d));
    }
    return c;
}
float3 skyColour(float2 uv,float h,float2 solar,float set,float dusk,float pan,float mirror){
    float y=saturate(uv.y/h);
    float3 zenith=lerp(float3(.043,.224,.65),float3(.282,.264,.632),set);
    float3 mid=lerp(float3(.06,.632,.947),float3(.921,.447,.545),set);
    float3 edge=lerp(float3(.777,.961,1.),float3(1.,.835,.52),set);
    zenith=lerp(zenith,float3(.031,.049,.209),dusk);
    mid=lerp(mid,float3(.209,.198,.528),dusk);
    edge=lerp(edge,float3(.996,.433,.358),dusk);
    float3 c=lerp(lerp(zenith,mid,saturate(y*1.34)),edge,pow(y,3.5));
    float2 pos=scaled(uv);
    float2 p=pos-float2(pan+.0043*TIME,0.);
    float2 streak=float2(p.x-1.17*p.y,p.y*8.);
    float cirrus=distNoise(streak*float2(3.,5.4)+SEED*59.);
    c=lerp(c,lerp(float3(.8,.97,1.),float3(1.,.658,.443),set),
        smoothstep(.56,.83,cirrus)*(.18+.63*y)*(.94-.68*dusk));
    float contrail=uv.y-.12+.176*(pos.x-.54*ASPECT)+.012*DAY;
    float lengthGate=smoothstep(-.58,.08,p.x)*smoothstep(.76,.12,p.x);
    c=lerp(c,sunlit,.62*lengthGate*stroke(contrail,.0012+lengthGate*.0009));
    float2 cloud=float2((uv.x-lerp(.765,.20,mirror))*ASPECT-pan,uv.y-h);
    cloud.x+=.034*sin(TIME*.07+SEED*16.);
    float2 distant=float2(cloud.x+(1.-2.*mirror)*ASPECT*.63,cloud.y);
    if(uv.y>h-.324) c=cloudscape(c,distant*2.35,set,dusk,1.);
    c=cloudscape(c,cloud/float2(.96,.83+.21*SEED),set,dusk,0.);
    float2 s=scaled(uv-solar);
    float r=length(s);
    float3 glow=lerp(float3(.39,.56,.75),float3(1.,.539,.149),set);
    float visible=(.43+.56*set)*(1.-smoothstep(.87,1.,DAY));
    c+=glow*visible*(.17*exp(-r*3.7)+.61*exp(-r*12.)+.95*exp(-r*40.));
    c=lerp(c,float3(1.,.99,.887),edgeIn(r-(.037+.019*set))*visible);
    c+=glow*.17*visible*exp(-abs(s.y)*141.-abs(s.x)*4.);
    float2 g=pos*77.;
    float flicker=.5+.5*sin(TIME*2.+hash(floor(g))*154.);
    c+=step(.975,hash(floor(g)))*edgeIn((length(frac(g)-.5)-.081)/77.)*flicker*dusk;
    return c;
}
float3 bay(float2 p,float h,float sun,float set,float dusk){
    float depth=max(.0,p.y-h);
    float dz=.038+depth;
    float wave=log2(dz)*33.;
    float2 row=float2(p.x/(dz*.518)+TIME*.52,wave+TIME*1.14);
    float n=noise(row*.68);
    float f=noise(row*float2(2.6,1.8)+float2(-TIME*1.34,TIME*.27));
    float3 haze=lerp(float3(.223,.791,.936),float3(1.,.582,.431),set);
    float3 sea=lerp(float3(.021,.306,.601),float3(.331,.228,.45),set);
    sea=lerp(sea,navy,dusk);
    float3 c=lerp(haze,sea,saturate(1.-exp(-depth*13.)));
    c+=float3(.017,.239,.193)*(1.-set)*smoothstep(.6,.84,n);
    c=lerp(c,sea,.36*smoothstep(.64,.68,n*.55+f*.45));
    float path=exp(-abs(p.x-sun)/(.041+depth*.51));
    float blaze=saturate(.06+path*1.34);
    float speck=step(.791-.244*path,n*.51+f*.49);
    c+=float3(.32,.398,.46)*step(.83,f)*(.14+(1.-set)*.32);
    c=lerp(c,lerp(float3(.79,.989,1.),sunlit,set),speck*(.49+.51*blaze));
    c+=path*lerp(float3(.15,.26,.19),float3(.715,.317,.072),set);
    float2 cell=float2(p.x*21.,p.y*66.)+float2(0.,.6*TIME);
    float2 z=frac(cell)-.5;
    z.x*=.79;
    float ray=min(abs(z.x),abs(z.y))+.16*length(z);
    float spin=hash(floor(cell));
    float scale=saturate(.5+.59*sin(TIME*4.3+spin*46.));
    c+=step(.864,spin)*edgeIn((ray-.073*scale)/41.)*(.37+.83*blaze)*scale;
    return c*(1.-.37*dusk);
}
float3 headland(float3 c,float2 p,float h,float set,float dusk,float mirror){
    float x=mirror>.5?ASPECT-p.x:p.x;
    float mask=saturate((x/ASPECT-.51)*3.)+.48*saturate(1.-x/.45);
    float3 blue=lerp(float3(.18,.433,.675),float3(.36,.235,.393),set);
    float3 ink=lerp(float3(.053,.279,.407),float3(.156,.139,.315),set);
    [unroll] for(int i=0;i<2;i++){
        float j=i;
        float ht=(.081+.112*mask-j*.049)*(.45*noise(float2(x*3.+SEED,8.+j*28.))+.55*distNoise(float2(x*10.,18.+j*9.)));
        float y=h-ht+.036*(1.-mask);
        float3 colour=lerp(blue,ink,j)*(.97-.35*dusk);
        float ridge=step(h-.014-j*.018,p.y);
        float land=edgeIn(y-p.y)*step(p.y,h+.006+j*.012);
        colour=lerp(colour,lerp(float3(.612,.878,.926),float3(.963,.589,.479),set),.36*ridge);
        c=lerp(c,colour,land*(.57+.39*j));
    }
    // Rectangular facades, roof pitches and rows of lit windows across the bay.
    float id=floor(x*48.);
    float f=frac(x*48.)-.5;
    float key=hash(float2(id,SEED*47.));
    float roof=h+.006-mask*(.018+.066*key*key)+abs(f)*.007;
    float tower=step(.32,mask)*edgeIn(roof-p.y)*step(p.y,h+.009);
    float3 wall=lerp(ink,blue,step(.09,f));
    wall=lerp(wall,lerp(float3(.92,.948,.892),float3(.947,.546,.37),set),.68*step(.57,key));
    wall=lerp(wall,ink,step(p.y,roof+.004));
    float windowLight=step(.18,frac(x*146.))*step(frac(x*146.),.64)*step(.64,frac(p.y*127.))*step(roof+.008,p.y);
    wall=lerp(wall,lerp(ink,sunlit,.94*set),windowLight);
    return lerp(c,wall,tower*.95);
}

// A carriage has a fixed wheelbase. Door, window, roof equipment and
// reflected sky all travel with the vehicle, with no moving image maps.
float3 train(float3 c,float2 uv,float rail,float night,float amount,float travel){
    float y=(uv.y-rail)/amount;
    if(y>0. || y<-.395) return c;
    float x=(uv.x*ASPECT-travel)/amount;
    if(x<0. || x>6.4) return c;
    float u=frac(x/1.6)*1.6-.8;
    float v=y+.187;
    float3 body=lerp(float3(.895,.945,.919),float3(.62,.521,.636),night);
    float3 shell=lerp(float3(.037,.347,.383),float3(.069,.148,.243),night);
    float3 band=float3(.995,.377,.143);
    float3 dark=float3(.035,.071,.134);
    float wheel=length(float2(abs(u)-.541,y+.034));
    c=lerp(c,navy,edgeIn((wheel-.043)*amount));
    c=lerp(c,dark,block(float2(u,y+.068)*amount,float2(.69,.028)*amount));
    c=lerp(c,dark,block(float2(u,y+.337)*amount,float2(.722,.009)*amount));
    c=lerp(c,shell,block(float2(abs(u)-.344,y+.353)*amount,float2(.165,.014)*amount));
    float frame=sdBox(float2(u,v),float2(.767,.123))-.023;
    float3 coat=lerp(body,shell,step(-.014,v));
    coat=lerp(coat,dark,.54*step(v,-.124));
    coat=lerp(coat,band,step(abs(v-.018),.006));
    coat=lerp(coat,body,step(abs(v-.032),.002));
    float cell=frac((u+.081)/.16)*.16-.08;
    float door=abs(u)-.48;
    float glass=sdBox(float2(cell,v+.053),float2(.065,.044))-.006;
    float3 pane=lerp(float3(.064,.231,.369),float3(.978,.657,.312),night);
    pane=lerp(pane,dark,.54*step(.0,v+.07));
    pane=lerp(pane,body,.26*step(.62,frac((u+.32*v)*4.)));
    pane=lerp(pane,sunlit,.78*step(abs(v+.085),.002)*night);
    pane=lerp(pane,dark,.43*step(abs(cell),.003));
    coat=lerp(coat,dark,edgeIn((glass-.004)*amount));
    coat=lerp(coat,pane,edgeIn(glass*amount));
    float inset=sdBox(float2(door,v),float2(.073,.112));
    coat=lerp(coat,dark,edgeIn((inset-.003)*amount));
    coat=lerp(coat,lerp(body,shell,.55),edgeIn(amount*inset));
    float small=sdBox(float2(abs(door)-.035,v+.046),float2(.018,.043))-.003;
    coat=lerp(coat,dark,edgeIn((small-.004)*amount));
    coat=lerp(coat,pane,edgeIn(small*amount));
    coat=lerp(coat,dark,stroke(door*amount,.0015*amount)*step(abs(v),.115));
    coat=lerp(coat,dark,.91*step(.11,v));
    coat=lerp(coat,sunlit,.75*stroke((v+.126)*amount,.002*amount));
    coat+=.13*smoothstep(.398,.49,frac(x*.5+TIME*.127));
    c=lerp(c,dark,edgeIn((frame-.005)*amount));
    return lerp(c,coat,edgeIn(frame*amount));
}
// The side of a moving coach. The centre comes from the same projection
// used for the glyphs. One repeat is the distance between lyric lines.
float3 express(float3 c,float2 uv,float set,float scale){
    float track=(uv.x-words.x)/1.18;
    if(inks[2].a<0. && track<-.5) return c;
    float u=frac(track+.5)-.5;
    float y=(uv.y-words.y)/scale;
    if(y<-.52 || y>.23) return c;
    float2 p=float2(u,y);
    float3 rim=lerp(float3(.85,.98,1.),float3(1.,.854,.635),set);
    float3 iron=float3(.026,.062,.154);
    float3 blue=lerp(float3(.013,.37,.423),float3(.06,.20,.32),set);
    float3 cream=lerp(float3(.827,.926,.897),float3(.826,.638,.576),set);
    float3 gold=lerp(float3(1.,.5,.108),float3(1.,.36,.169),set);
    float a=abs(u);
    float distance=(uv.x+.45*uv.y)*1.45+TIME*.39;
    float sheen=.5+.5*cos(distance*3.);
    // Wheel bogies, coupler, rooftop ventilators, and an articulated pantograph.
    float wheel=length(float2((abs(a-.337)-.042)*1.6,y-.177));
    c=lerp(c,iron,edgeIn(wheel-.049));
    c=lerp(c,blue,stroke(wheel-.028,.002));
    c=lerp(c,iron,block(float2(u,y-.166),float2(.437,.018)));
    c=lerp(c,iron,block(float2(u,y-.124),float2(.5,.012)));
    c=lerp(c,iron,block(float2(a-.284,y+.406),float2(.114,.019)));
    c=lerp(c,blue,block(float2(a-.284,y+.41),float2(.109,.012)));
    c=lerp(c,iron,step(.54,frac(155.*u))*block(float2(a-.282,y+.41),float2(.101,.009)));
    float collector=abs(abs(u+.02)+1.27*abs(y+.449)-.066);
    c=lerp(c,iron,max(stroke(collector,.0035),block(float2(u+.02,y+.504),float2(.073,.004))));
    float shell=sdBox(p+float2(0.,.119),float2(.457,.244))-.029;
    c=lerp(c,iron,edgeIn(shell-.005));
    if(shell>.004) return c;
    float3 body=cream*(.78+.18*sheen+.16*step(y,-.351));
    body=lerp(body,iron,stroke(y+.347,.0025));
    body=lerp(body,blue*1.26,stroke(y+.367,.006));
    body=lerp(body,rim,stroke(y+.379,.0024));
    // Tall glass catches the bright horizon and a passing reflection of wires.
    float2 panel=float2((frac(5.33333*u+.5)-.5)*.1875,y+.237);
    float pane=sdBox(panel,float2(.076,.071))-.009;
    float sky=step(panel.y,-.019);
    float3 reflection=lerp(float3(.064,.325,.47),float3(.594,.44,.498),set);
    float3 glass=lerp(iron,reflection,.43+.49*sky);
    glass=lerp(glass,rim,(.19+.39*set)*smoothstep(.066,-.057,panel.y)*sheen);
    glass=lerp(glass,rim,.74*stroke(panel.y+.058,.0032));
    glass=lerp(glass,iron,.41*stroke(panel.y+.034-.026*sin(distance*4.),.0021));
    glass=lerp(glass,iron,.85*stroke(panel.x,.0021));
    glass=lerp(glass,cream,.21*step(frac(distance*1.9),.20));
    body=lerp(body,iron,edgeIn(pane-.006));
    body=lerp(body,glass,edgeIn(pane));
    body=lerp(body,rim,.74*stroke(panel.y-.084,.0014)*step(abs(panel.x),.073));
    // Enamel below the windows is reserved for the line, including the hold.
    float3 enamel=blue*(.88+.12*sheen-.65*y);
    enamel+=float3(.015,.062,.081)*smoothstep(.76,.99,cos(distance*2.1));
    body=lerp(body,enamel,step(-.131,y));
    body=lerp(body,gold,stroke(y+.119,.009));
    body=lerp(body,rim,stroke(y+.101,.0019));
    body=lerp(body,rim,stroke(y-.109,.0027));
    body=lerp(body,gold,stroke(y-.119,.003));
    body=lerp(body,iron,step(.135,y));
    float2 door=float2(a-.377,y+.105);
    float seam=sdBox(door,float2(.077,.21))-.008;
    body=lerp(body,iron,edgeIn(seam-.004));
    float3 leaf=lerp(cream*.77,enamel*1.15,.54);
    leaf=lerp(leaf,iron,stroke(door.x,.0027));
    float inset=sdBox(float2(abs(door.x)-.04,y+.208),float2(.019,.069))-.007;
    leaf=lerp(leaf,iron,edgeIn(inset-.004));
    leaf=lerp(leaf,glass,edgeIn(inset));
    leaf=lerp(leaf,rim,.8*stroke(abs(door.x)-.007,.00165)*step(abs(door.y),.209));
    leaf=lerp(leaf,rim,block(float2(abs(door.x)-.015,door.y-.081),float2(.002,.028)));
    body=lerp(body,leaf,edgeIn(seam));
    body=lerp(body,rim,.51*stroke(seam-.005,.0012));
    body+=rim*.087*smoothstep(.12,0.,abs(frac(distance)-.65));
    body+=rim*.31*exp(-abs(y+.352)*64.)*sheen;
    return lerp(c,body,edgeIn(shell));
}

// A pair of straps in the empty carriage. Small, phase-shifted pendulums
// move against the steady window edge and the much faster passing posts.
float3 interior(float3 c,float2 p,float set){
    float3 deep=float3(.03,.072,.149);
    float3 chrome=lerp(float3(.39,.687,.756),float3(.74,.478,.335),set);
    float glint=p.x+.35*p.y+.09*sin(TIME*.42);
    c=lerp(c,sunlit,.075*step(.82,frac(glint*1.43))+.13*stroke(frac(glint*1.43)-.787,.009));
    float2 q=p-float2(.5*ASPECT,.49);
    float d=sdBox(q,float2(ASPECT*.441,.322))-.067;
    float3 panel=lerp(deep,chrome,.23+.046*sin(p.x*28.));
    panel=lerp(panel,deep,step(d,.037));
    panel=lerp(panel,chrome,stroke(d-.015,.006));
    panel=lerp(panel,sunlit,stroke(d-.009,.0019));
    panel=lerp(panel,deep,stroke(p.y-.925,.015));
    panel=lerp(panel,chrome,stroke(p.y-.906,.003));
    c=lerp(c,panel,edgeIn(-d));
    c=lerp(c,deep,stroke(p.y-.036,.02));
    c=lerp(c,chrome,stroke(p.y-.028,.005));
    c=lerp(c,sunlit,stroke(p.y-.023,.0017));
    if(p.y<.51){
        [unroll] for(int a=0;a<2;a++){
            float i=a;
            float pivot=ASPECT*(.889-i*.143);
            float turn=.105*sin(TIME*3.22+i*.39)+.042*sin(TIME*1.53+SEED);
            float2 z=rotate(p-float2(pivot,.032),turn);
            float h=.267-i*.048;
            float belt=sdBox(z-float2(0.,h*.5-.017),float2(.018,h*.5));
            c=lerp(c,deep,edgeIn(belt-.004));
            c=lerp(c,lerp(deep,chrome,.36),edgeIn(belt));
            c=lerp(c,sunlit,.57*stroke(z.x+.013,.0018)*step(z.y,h-.017));
            c=lerp(c,chrome,edgeIn(abs(length(z-float2(0.,.043))-.005)-.002));
            float ring=length(z-float2(0.,h+.034));
            c=lerp(c,deep,stroke(ring-.061,.016));
            c=lerp(c,lerp(chrome,sunlit,.39),stroke(ring-.061,.012));
            c=lerp(c,sunlit,stroke(ring-.068,.003)*step(0.,z.x));
            c=lerp(c,deep,block(z-float2(0.,h-.033),float2(.026,.017)));
        }
    }
    return c;
}
float3 pier(float3 c,float2 p,float rail,float set,float dusk,float drift){
    float y=p.y-rail;
    float3 steel=lerp(float3(.069,.163,.284),float3(.083,.085,.19),set);
    float3 rim=lerp(float3(.627,.851,.947),float3(1.,.706,.427),set);
    float3 paving=lerp(float3(.274,.452,.588),float3(.368,.263,.386),set);
    float x=p.x+drift;
    float edge=frac(x*4.7);
    float post=stroke((edge-.5)/4.7,.0033)*step(-.109,y);
    c=lerp(c,steel,post);
    c=lerp(c,rim,stroke((edge-.511)/4.7,.00068)*step(-.109,y));
    c=lerp(c,steel,stroke(y+.103,.0045));
    c=lerp(c,rim,stroke(y+.106,.0014));
    c=lerp(c,steel,stroke(y+.033,.0027));
    if(y>=0.){
        float2 tile=float2((x-.44*y)*5./(1.+y*2.),y*18.);
        float joint=min(abs(frac(tile.x)-.5),abs(frac(tile.y)-.5));
        float3 floorCol=paving*(.77+.22*hash(floor(tile+.5)));
        floorCol*=.69+.31*smoothstep(.0,.015,joint);
        floorCol=lerp(floorCol,rim,step(y,.006));
        floorCol=lerp(floorCol,steel,step(.006,y)*step(y,.026));
        floorCol=lerp(floorCol,navy,step(.031,y)*step(y,.047));
        floorCol=lerp(floorCol,rim,stroke(y-.028,.0019));
        float2 bumps=frac(float2(x*82.,y*185.))-.5;
        float3 strip=lerp(float3(.984,.746,.239),float3(.927,.383,.172),set);
        strip*=.81+.19*step(length(bumps),.26);
        floorCol=lerp(floorCol,strip,step(.065,y)*step(y,.085));
        float shadow=step(.77,frac(x*4.7+7.*y));
        c=lerp(floorCol,steel,.36*shadow+.28*dusk);
    }
    return c;
}
float3 pole(float3 c,float2 p,float top,float x,float factor,float3 col){
    float2 v=(p-float2(x,top))/factor;
    if(v.y<-.08 || abs(v.x)>.25) return c;
    float shaft=stroke(v.x*factor,.011*factor)*step(.0,v.y);
    c=lerp(c,col,shaft);
    c=lerp(c,col+float3(.12,.18,.23),stroke((v.x+.007)*factor,.002*factor)*step(.0,v.y));
    float arm=block((v-float2(.015,.081))*factor,float2(.143,.006)*factor);
    arm+=block((v-float2(.025,.157))*factor,float2(.096,.004)*factor);
    arm+=stroke((abs(v.x)+v.y-.203)*.707*factor,.0026*factor)*step(.082,v.y)*step(v.y,.201);
    c=lerp(c,col,saturate(arm));
    float2 node=float2(abs(abs(v.x-.016)-.11),v.y-.056);
    float insulator=step(abs(node.y),.023)*stroke(node.x*factor,(.005+.004*step(.37,frac(node.y*137.)))*factor);
    c=lerp(c,col,insulator);
    c=lerp(c,col,block((v-float2(.032,.234))*factor,float2(.023,.043)*factor));
    c=lerp(c,col*.73,block((v-float2(.035,.199))*factor,float2(.027,.006)*factor));
    c=lerp(c,col,stroke((length((v-float2(.021,.261))*float2(1.,.56))-.032)*factor,.0018*factor));
    return c;
}
float3 crossing(float3 c,float2 z,float scale,float night){
    float2 p=z/scale;
    if(abs(p.x)>.132 || p.y<-.115) return c;
    float3 steel=lerp(float3(.057,.124,.237),float3(.057,.043,.124),night);
    float3 yellow=lerp(float3(1.,.781,.135),float3(1.,.454,.105),night);
    float3 side=lerp(steel,yellow,step(.52,frac((p.y+.55*p.x)*12.)));
    c=lerp(c,steel,stroke(p.x*scale,.017*scale)*step(0.,p.y));
    c=lerp(c,side,stroke(p.x*scale,.013*scale)*step(0.,p.y));
    c=lerp(c,steel,stroke((p.x-.026)*scale,.0018*scale)*step(.113,p.y));
    c=lerp(c,steel,block((p-float2(0.,.134))*scale,float2(.099,.009)*scale));
    [unroll] for(int i=0;i<2;i++){
        float2 b=rotate(p,(float(i)*2.-1.)*.681);
        float3 stripe=lerp(yellow,steel,step(.5,frac((b.x+.018)*12.5)));
        c=lerp(c,steel,block(b*scale,float2(.128,.021)*scale));
        c=lerp(c,stripe,block(b*scale,float2(.125,.018)*scale));
    }
    c=lerp(c,steel,edgeIn((length(p)-.007)*scale));
    float2 q=float2(abs(p.x)-.054,p.y-.132);
    float glow=.5+.5*sin(TIME*4.18)*sign(p.x);
    float r=length(q);
    c=lerp(c,steel,edgeIn((r-.051)*scale));
    c=lerp(c,float3(.025,.037,.092),edgeIn((length(q-float2(0.,.003))-.042)*scale));
    c=lerp(c,float3(.109,.072,.138)+float3(1.,.135,.074)*glow,edgeIn((r-.031)*scale));
    c+=float3(.87,.099,.033)*glow*glow*exp(-r*36.);
    c=lerp(c,sunlit,.64*glow*edgeIn((length(q+float2(.009,.014))-.006)*scale));
    float2 plate=p-float2(0.,.229);
    c=lerp(c,steel,block(plate*scale,float2(.046,.031)*scale));
    c=lerp(c,float3(.786,.845,.859),block(plate*scale,float2(.042,.027)*scale));
    float chevron=abs(plate.x)-.016;
    c=lerp(c,steel,edgeIn((abs(chevron+.72*abs(plate.y))-.004)*scale)*step(abs(plate.y),.015));
    return c;
}
float3 birds(float3 c,float2 p,float sunset,float breeze) {
    float x=frac(TIME*.038+SEED)*1.62-.3;
    float2 q=p-float2(ASPECT*x,.26+.093*sin(TIME*.39));
    if(abs(q.x)<.36 && abs(q.y)<.24) {
        [unroll] for(int j=0;j<7;j++){
            float key=hash(float2(j+1.,SEED));
            float w=.009+.014*key;
            float2 z=q+float2(.05*j,.18*key-.09+.034*sin(TIME*.84+j));
            float flap=sin(TIME*(3.99+key)+j*1.612);
            float f=abs(z.x)/w;
            float rise=w*f*(.45*flap+.31-.42*f);
            float bird=edgeIn(abs(z.y+rise)-(.11-.075*f)*w)*step(f,1.);
            c=lerp(c,lerp(navy,sunlit,.83*sunset),bird);
        }
    }
    return c;
}
float3 spring(float3 c,float2 p,float s,float phase,float opacity,float sunset){
    float t=TIME*(.86+.28*s);
    float2 sheet=p*float2(3.1,2.8)*s+float2(-.23*t,-.26*t)+phase*8.2;
    float2 cell=floor(sheet);
    float value=hash(cell+SEED*13.);
    float2 centre=.5+.24*sin(t*float2(1.3,.84)+value*float2(39.,24.));
    float2 leaf=(frac(sheet)-centre)/float2(3.1,2.8)/s;
    float2 v=rotate(leaf,value*25.+t*1.53);
    float lengthLeaf=(.006+.015*value)/s;
    v.y/=.41+.23*sin(3.4*t+value*75.);
    float d=length(v)-lengthLeaf*.85-.2*v.x;
    d=max(d,v.x-abs(v.y)*1.3-lengthLeaf*.73);
    float3 hue=lerp(float3(1.,.685,.765),float3(1.,.961,.869),step(v.y,v.x*.14));
    c=lerp(c,hue,edgeIn(d)*step(.55,value)*opacity);
    return c;
}
float4 stage_ps(float4 pos:SV_Position):SV_Target {
    float2 uv=local(pos);
    float k=SHOT;
    bool cabin=k==2.;
    float coach=abs(inks[2].a);
    float mirror=(abs(k-1.)<.5 || abs(k-5.)<.5)?1.:0.;
    float nearTrain=abs(k-7.)<.5?1.:0.;
    float quiet=abs(k-4.)<.5?1.:0.;
    float far=k>7.5?1.:0.;
    float t=smoothstep(0.,1.,PHASE);
    float pan=(t-.5)*(.124+.09*SEED)*(1.-2.*mirror);
    float2 p=scaled(uv);
    float h=.68+.045*sin(k*1.5)+.041*quiet-.039*nearTrain-.031*far;
    if(cabin) h=.574;
    if(k==5.) h=.824;
    float rail=coach>0.?words.y+.223*coach:.84+.032*quiet;
    float set=smoothstep(.27,.817,DAY);
    float dusk=smoothstep(.827,1.,DAY);
    float2 solar=float2(lerp(.604,.35,mirror)+.038*SEED+pan*.5,
        h-.395+.349*smoothstep(.33,.91,DAY)+.092*dusk);
    float3 c;
    if(uv.y<h){
        c=skyColour(uv,h,solar,set,dusk,pan,mirror);
        c=birds(c,p,set,pan);
    } else {
        c=bay(p,h,solar.x*ASPECT,set,dusk);
    }
    float2 coast=p-float2(pan*.31-(cabin?.163*PHASE:0.),0.);
    if(uv.y>h-.224 && uv.y<h+.028) c=headland(c,coast,h,set,dusk,mirror);
    float3 iron=lerp(float3(.029,.095,.195),float3(.067,.056,.143),set);
    float crossingView=(abs(k-6.)<.5 || abs(k-3.)<.5 || abs(k-1.)<.5)?1.:0.;
    float poleX=lerp(.897,.097,mirror)*ASPECT+pan;
    float top=-.053+.147*quiet+.07*far+.084*crossingView;
    if(!cabin && k<7.5 && (k!=4. || DAY<.44)){
        // Catenaries sag between supports, in their own depth planes.
        float u=(p.x-poleX)*(1.-mirror*2.);
        [unroll] for(int j=0;j<4;j++){
            float v=j;
            float y=top+.041+(v>1.?.086:.0)+.014*v-.142*u-.073*u*u;
            float offset=(v==0. || v==2.?-.094:.126);
            y+=offset*.142;
            c=lerp(c,iron,stroke(p.y-y,.00073+(v==2.?.00055:0.))*.92);
        }
        c=pole(c,p,top,poleX,1.,iron);
        float run=.39+.032*k;
        float y=run-.104*(p.x-.51)+.07*pan;
        if(k<5.5 && k!=4. && coach==0.){
            c=lerp(c,iron,stroke(p.y-y,.0011));
            c=lerp(c,iron,stroke(p.y-y-.019,.00076));
            c=lerp(c,iron,stroke(p.x-.7-pan,.0011)*step(abs(p.y-y-.01),.01));
        }
    }
    if(cabin){
        float u=frac(TIME*.33+SEED)*1.7-.35;
        c=pole(c,p,-.08,ASPECT*u,1.16,iron);
        c=lerp(c,iron,.86*stroke(p.y-.791,.015));
        c=lerp(c,sunlit,.74*stroke(p.y-.776,.002));
        c=lerp(c,iron,.84*step(.78,p.y)*stroke(frac((p.x-TIME*1.3)*1.9)-.45,.014));
    } else if(k<7.5 && quiet<.5){
        c=pier(c,p,rail,set,dusk,-pan*1.4);
        float arrival=nearTrain>.5?PHASE*1.62-.064:frac(TIME*.079+SEED)*2.-.31;
        float mag=nearTrain>.5?1.52:.78;
        if(coach>0.){
            c=express(c,uv,set,coach);
        }else if(nearTrain>.5 || k<3.5){
            float trainX=lerp(ASPECT+.05,-6.4*mag-.07,arrival);
            c=train(c,uv,rail, set,mag,trainX);
        }
        if(crossingView>.5){
            float x=lerp(.793,.207,mirror)*ASPECT+pan*1.91;
            c=crossing(c,p-float2(x,.304+.047*pan),.94+.19*step(k,5.5),set);
        }
    }
    if(quiet>.5 && DAY>.46 || far>.5){
        float2 d=p-float2(ASPECT*.5,.47);
        float a=frac(TIME*.076+SEED);
        float2 tail=rotate(d,-.55)+float2(1.75*a-.93,.25);
        float flare=exp(-abs(tail.y)*630.-abs(tail.x)*14.)*step(.0,tail.x);
        c+=float3(1.,.87,.78)*flare*smoothstep(.28,.47,a)*smoothstep(.8,.52,a);
    }
    float petals=(.42+.33*crossingView+.23*nearTrain)*(1.-edit.w);
    c=spring(c,p,1.54,0.,petals,set);
    c=spring(c,p,.62,1.,petals*.83,set);
    float2 light=scaled(uv-solar);
    float r=length(light);
    c+=float3(1.,.62,.24)*exp(-r*5.)*(.07+.17*set+.07*BEAT)*(1.-dusk);
    float2 vignette=(uv-.5);
    c*=1.-.25*dot(vignette,vignette);
    c=lerp(c,navy,.044+.064*edit.w);
    if(cabin) c=interior(c,p,set);
    // The edge of the station awning wipes past the lens over the cut.
    if(abs(edit.x)>.001 && edit.y!=7. && edit.y!=0.){
        float d=uv.x-.082*uv.y;
        float edge=(edit.x>0.?1.-d:d+.082)-1.16*abs(edit.x);
        float3 cover=lerp(iron,float3(.285,.419,.541),stroke(edge-.002,.005));
        c=lerp(c,cover,edgeIn(edge));
    }
    float strength=coach>0.?0.:readability(uv);
    float lightness=dot(c,float3(.24,.64,.12));
    c=lerp(c,float3(.025,.125,.35),saturate(strength)*(.12+.20*lightness));
    if(syllable.w>.001) {
        float2 glint=scaled(uv-syllable.xy);
        glint.y-=syllable.z*(coach>0.?.48:.61);
        float horizon=exp(-abs(glint.y)*230.-abs(glint.x)*4.5);
        float spill=exp(-length(glint*float2(.7,2.))*11.);
        c+=float3(1.,.71,.35)*syllable.w*(.24*horizon+.075*spill);
    }
    c+=grain(uv)*.032;
    return pigment(pos,c);
}
