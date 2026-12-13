// 光认得你. The original six studies supply the stone, relief and sky.
// Silk, stair treads, the projected shadow and the two suns have independent
// positions. Directions are expressed in camera space, not in texel offsets.
Texture2D<float4> study : register(t5);
SamplerState limestone : register(s1);

float3 stone(float2 tile,float2 uv){
    return study.SampleLevel(limestone,(tile+clamp(uv,.004,.996))/float2(2,3),0.).rgb;
}
float rough(float2 p) {
    return noise(p*51.)*.42+noise(p*186.)*.29+noise(p*303.)*.19+hash(floor(p*1345.))*.1;
}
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
float3 arcade(float2 uv,float t){
    // Project the near pier independently of the colonnade's vanishing point.
    float a=smoothstep(0.,4.1,t);
    float2 c=float2(.953,.696);
    float2 v=c+(uv-c)*(.987-.109*a);
    float2 front=v+float2(.031*a,0.);
    float3 old=stone(float2(0,0),v);
    float3 nearWall=stone(float2(0,0),front);
    // The fastened end is on the near pier. Sample undyed stone under the cloth.
    float2 knot=float2(.667,.508);
    float2 f=front-knot;
    if(abs(f.y)<.158 && f.x<.012 && f.x>-.4) {
        float3 clean=stone(float2(0,0),float2(front.x,.287+.55*f.y));
        float mask=smoothstep(.153,.10,abs(f.y))*smoothstep(.014,-.001,f.x);
        nearWall=lerp(nearWall,clean,mask);
    }
    float3 wall=lerp(old,nearWall,1.-smoothstep(.696,.74,front.x));
    float b=1.-smoothstep(.0,.31,abs(v.x-.83));
    float beam=b*exp(-16.*abs(v.y-.692+.38*(v.x-.95)));
    wall+=float3(1.,.579,.264)*beam*(.081+.046*sin(t*1.5));
    wall=silk(wall,float2(-f.x*1.777,f.y),.487,.057,.051,1.);
    float spot=smoothstep(.24,.01,length(scaled(front-float2(.64,.44))));
    wall+=float3(.92,.47,.12)*spot*(.035+.019*sin(t*2.+SEED));
    return wall;
}

float3 stairs(float2 uv,float t) {
    float tr=smoothstep(3.82,6.81,t);
    float2 p=scaled(uv-.5);
    float2 v=rotate(p,-.39);
    float height=v.y+.028*tr;
    float z=height*9.2;
    float stepY=frac(z);
    float riser=1.-smoothstep(.021,.124,stepY);
    float stair=smoothstep(-.316,-.264,height);
    float2 tile=float2(v.x*2.5+hash(floor(z).xx),z);
    float2 pavement=frac(float2(v.x*2.47,v.y*3.87));
    float joints=lerp(min(pavement.x,pavement.y),frac(tile.x*.43),stair);
    float g=rough(v+.48);
    float l=.895+.52*(g-.49)+.037*noise(p*15.);
    float pits=smoothstep(.704,.79,g);
    l*=1.-.28*exp(-joints*532.)-.56*pits-.45*riser*stair;
    l+=.186*stair*exp(-abs(stepY-.969)*57.);
    // A sharp-edged shadow peels off the landing, leaving the round reflection.
    float sun=smoothstep(-.51,-.495,p.x+.63*p.y-.26*tr);
    float3 c=lerp(float3(.167,.106,.069),float3(.976,.72,.505),sun)*l;
    float2 feet=float2(-.46+.56*tr,.335-.857*tr);
    float2 a=rotate(p-feet,.585);
    float along=-a.y;
    float2 at=float2(.304,.541)+float2((p.x-feet.x)/1.776,p.y-feet.y);
    float stride=sin(8.25*t);
    float2 shadow=rotate(p-feet,.622);
    float cast=sdBox(shadow-float2(0,.374),float2(.058+.012*cos(28*shadow.y),.368));
    float head=length(shadow-float2(.0,.797))-.034;
    c*=1.-.74*smoothstep(.022,-.004,min(cast,head));
    if(along>-.037 && along<.466 && abs(a.x)<.158) {
        float3 cloak=stone(float2(1,0),at+float2(.004*stride,.0));
        float edge=smoothstep(.25,.145,dot(cloak,float3(.46,.44,.10)));
        float body=smoothstep(.149,.093,abs(a.x-.008))*smoothstep(.45,.407,along)*smoothstep(-.035,.009,along);
        c=lerp(c,cloak*1.42,body*edge);
    }
    float2 f=rotate(p+float2(1.,-.323+.26*tr),-.35);
    c=silk(c,f,.94,.122,.063,.97*(1.-smoothstep(4.68,5.8,t)));
    return c;
}

float3 reflection(float2 uv,float t) {
    float a=smoothstep(5.7,8.,t);
    float2 p=scaled(uv-float2(.5,.474));
    float2 st=rotate(p,.052*(1.-a))*(1.-.043*a);
    float2 v=st/float2(1.776,1)+float2(.501,.478);
    float3 detail=stone(float2(0,1),v);
    float d=length(st);
    float fill=1.-smoothstep(.366,.406,d);
    float3 shade=detail*(.25+.73*smoothstep(.152,.816,a))+.015;
    float shadow=smoothstep(.09,.11,abs(st.x+.665*st.y+.937*a-.37));
    float key=smoothstep(5.94,6.87,t);
    shade*=lerp(.26+shadow*.74,1.,key);
    shade+=float3(.094,.06,.036)*fill;
    return shade;
}
float3 vault(float2 uv,float t) {
    float u=smoothstep(7.99,8.77,t);
    float zoom=.574+.412*u;
    float2 p=scaled(uv-float2(.5,.474));
    float2 q=rotate(p,-.106+.129*u)*zoom;
    float r=length(q);
    // The rim stays on the sun's centre. The coffered recesses recede as
    // we look up. Light and drifting dust do not rotate with the masonry.
    float2 uv2=q/float2(1.776,1)+float2(.497,.474);
    float3 c=stone(float2(1,1),uv2);
    float ring=edgeIn(abs(r-.206)-.0014);
    c+=float3(.21,.151,.096)*ring;
    float2 ray=rotate(p,.56+.055*cos(TIME*1.14));
    float mist=exp(-9.8*abs(ray.y+.033))*smoothstep(.08,-.31,ray.x);
    float shaft=noise(float2(46*ray.y/(1.-min(.3,ray.x)),t*.309));
    c+=float3(1.,.688,.359)*(.33+.26*shaft)*mist;
    return c;
}
float3 marble(float2 uv,float t) {
    float f=smoothstep(9.16,12.25,t);
    float2 v=(uv-float2(.611,.505))*(.933+.06*f)+float2(.624,.497);
    float3 c=stone(float2(0,2),v);
    float2 p=scaled(uv-float2(.519,.642));
    float2 ray=rotate(p,.54);
    float sun=exp(-12.*abs(ray.x+.168-.32*f));
    float halo=exp(-5.*length(p+float2(.04,.09)));
    c*=.68+.38*f+.41*sun;
    c+=float3(1.,.693,.40)*(.19*sun+.31*halo)*smoothstep(.46,-.01,p.y);
    return c;
}
float3 plains(float2 uv,float t) {
    float f=smoothstep(11.87,16.,t);
    float2 v=(uv-.5)*(.879+.104*f)+float2(.518-.018*f,.484+.016*f);
    float2 knot=float2(.166,.494);
    float2 p=scaled(v-knot);
    float3 c=stone(float2(1,2),v);
    if(v.x>.19 && v.x<.545 && v.y>.427 && v.y<.615) {
        float3 sky=stone(float2(1,2),float2(v.x,v.y-.125));
        float blend=smoothstep(.19,.212,v.x)*smoothstep(.54,.49,v.x)*smoothstep(.096,.053,abs(v.y-.529));
        c=lerp(c,sky*float3(1.027,1.04,1.034),blend);
    }
    c=silk(c,float2((v.x-knot.x)*1.776,v.y-knot.y),.587,.026,.022,.97);
    float haze=exp(-8.*length(p-float2(1.24,.178)));
    c+=float3(.165,.091,.027)*haze;
    // Birds above the distant ridge; one wing leads the other on each stroke.
    [unroll] for(int i=0;i<4;i++){
        float j=float(i);
        float2 bird=scaled(uv-float2(.428-.029*j+.043*(t-12.),.35+.031*j+.024*cos(4*j+.74*t)));
        float x=abs(bird.x);
        float y=bird.y+.0031*sin(t*5.1+j*5.)*saturate(x*118.)+.0017*sin(x*318.);
        c=lerp(c,float3(.09,.053,.019),edgeIn(abs(y)-.0009)*smoothstep(.012,.003,x)*.84);
    }
    return c;
}

float4 stage_ps(float4 pos:SV_Position):SV_Target {
    float2 uv=local(pos);
    float t=camera.x;
    float3 c;
    float2 p=scaled(uv-.5);
    // Cover the splice with the travelling edge of the cloth or a shaft of light.
    if(t<3.68 || t>=15.57){
        c=arcade(uv,t>15.?0.:t);
        if(t>=15.57) {
            float gate=smoothstep(15.57,16.,t);
            c=lerp(plains(uv,t),c,smoothstep(.0,.21,gate*1.21-uv.x));
        }
    }else if(t<4.19) {
        float s=smoothstep(3.68,4.19,t);
        float2 f=rotate(p,.47);
        float d=f.y+.093*sin(4.*f.x+TIME*4.)+.95-1.9*s;
        c=lerp(arcade(uv,t),stairs(uv,t),smoothstep(.028,-.028,d));
        c=lerp(c,float3(.49,.058,.016)*(.77+.32*sin(47*d)),smoothstep(.13,.034,abs(d)));
    }else if(t<5.92) c=stairs(uv,t);
    else if(t<6.53){
        float a=smoothstep(5.92,6.53,t);
        c=lerp(stairs(uv,t),reflection(uv,t),smoothstep(0.,.27,a*1.27-uv.y));
    }else if(t<7.974) c=reflection(uv,t);
    else if(t<8.042) c=lerp(reflection(uv,t),vault(uv,t),smoothstep(7.974,8.042,t));
    else if(t<9.22) c=vault(uv,t);
    else if(t<9.72){
        float b=smoothstep(9.22,9.72,t);
        float j=b*1.39-(.64*uv.x+.52*uv.y);
        c=lerp(vault(uv,t),marble(uv,t),smoothstep(.0,.223,j));
        c+=float3(.25,.14,.079)*exp(-18*abs(j-.1));
    }else if(t<11.81) c=marble(uv,t);
    else if(t<12.39){
        float cut=smoothstep(11.81,12.39,t);
        float k=smoothstep(0.,.26,cut*1.27-uv.x);
        c=lerp(marble(uv,t),plains(uv,t),k);
    }else c=plains(uv,t);
    float grain0=grain(uv);
    float beam=exp(-6.*abs(p.x+.62*p.y-.154*sin(TIME*.64)));
    c+=float3(1.,.722,.422)*motes(p,TIME)*(.058+beam*.41);
    c*=1.-.226*dot(uv-.5,uv-.5);
    c*=1.+.225*grain0;
    c+=.021*grain0;
    float reveal=readability(uv);
    if((t>=4.0 && t<6.) || (t>=8. && t<9.47) || t>=12.12)
        c=lerp(c,float3(1.,.782,.586),.265*reveal);
    else c*=1.-.24*reveal;
    return pigment(pos,c);
}
