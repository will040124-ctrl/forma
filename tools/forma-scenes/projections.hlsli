// Shadows and reflected light reaching the station wall. Coordinates are measured
// in frame heights. These masks only change the light, never the albedo or type.
float2 rotate2d(float2 p,float rad){
    float s,c; sincos(rad,s,c);
    return float2(c*p.x-s*p.y,s*p.x+c*p.y);
}
// Integral of a softened edge over a strip. Thin bars lose their umbra at
// long distances. A distance-field blur alone leaves even a hairline 50% dark.
float strip(float d,float halfWidth,float spread){
    float x=abs(d);
    return soft(x-halfWidth,spread)-soft(x+halfWidth,spread);
}
float shaft(float2 q,float2 a,float2 b,float r,float spread){
    return strip(scar(q,a,b),r,spread);
}

// The iron chapter ring is open to the sky on BOTH sides. The dial, hands
// and canopy occupy different planes along the same bundle of rays.
float numeral(float2 q,float angle,float blur){
    float hour=floor(angle+.5);
    float2 v=rotate2d(q,-hour*.523598776);
    v.y+=.462;
    float h=hour<.5?hour+12.:hour;
    bool vMark=h>=4.5&&h<=8.5;
    bool xMark=h>8.5;
    bool prefix=h==9.;
    float count=vMark?h-5.:(xMark?abs(h-10.):h);
    float wide=(vMark||xMark)?1.:0.;
    float advance=.026;
    float left=-.5*(count*advance+.063*wide);
    float ax=left+.0315+(prefix?advance:0.);
    float first=left+.013+(prefix?0.:.063*wide);
    float iBar=clamp(floor((v.x-first)/advance+.5),0.,max(0.,count-1.));
    float d=strip(v.x-first-iBar*advance,.0059,blur)*step(.5,count);
    float tx=v.x-ax;
    float stroke=(vMark?abs(tx):tx)+v.y*.466;
    float crossbar=strip(stroke,.0068,blur);
    if(xMark)crossbar=max(crossbar,strip(tx-v.y*.466,.0045,blur));
    float serif=strip(abs(v.y)-.046,.0034,blur)*soft(abs(v.x)+left,blur);
    return max(serif,max(d,wide*crossbar)*strip(v.y,.047,blur));
}

float clockHand(float2 q,float reach,float width,float blur){
    float y=-q.y;
    float neck=lerp(width*.49,width,smoothstep(.02,.64,y/reach));
    neck*=1.-.92*smoothstep(.79,1.,y/reach);
    float blade=strip(q.x,neck,blur)*strip(y-.5*reach,.5*reach,blur);
    float boss=strip(length(q-float2(0,.091)),width*1.13,blur);
    return max(blade,max(boss,strip(q.x,.52*width,blur)*strip(y+.052,.052,blur)));
}
float dial(float2 pos,float t,out float through){
    // The far side of the dial lies farther from the receiver. The finite
    // angular radius of the source softens its shadow proportionally.
    float2 q=pos-float2(1.135-.0307*t,.508-.0068*t);
    q=float2(1.10*q.x+.256*q.y,-.12*q.x+.93*q.y);
    float r=length(q);
    float blur=.0109+.0056*clamp(q.x-.53*q.y,-.76,.76);
    float br=blur*.8;
    float iron=strip(r-.614,.023,br);
    iron=max(iron,strip(r-.582,.004,blur));
    iron=max(iron,strip(r-.522,.0055,blur));
    iron=max(iron,strip(r-.406,.007,blur));
    float theta=atan2(q.x,-q.y+.0000001)*1.909859317;
    float sector=frac(theta+.5)-.5;
    float tooth=frac(theta*5.+.5)-.5;
    float index=1.-step(.1,abs(sector));
    float tick=strip(tooth*.0578,.0035+.005*index,blur);
    float gap=1.-.92*strip(theta+1.47,.29,.018); // bent and missing minute marks
    iron=max(iron,tick*strip(r-.553,.023+.008*index,blur)*gap);
    [branch]if(abs(r-.462)<.079)
        iron=max(iron,numeral(q,theta,blur*.85)*(1.-.88*strip(theta-4.,.24,.068)));
    // Mounts run into the frame of the station roof, beyond the circular rim.
    float2 support=rotate2d(q,.48);
    float brackets=strip(support.y,.018,br)*soft(.594-abs(support.x),br);
    brackets=max(brackets,strip(q.x,.013,br)*soft(.594-abs(q.y),br));
    brackets=max(brackets,strip(abs(support.y)-.035,.0038,blur)*soft(.604-abs(support.x),blur));
    iron=max(iron,brackets);
    float2 axle=q-float2(.005,.003);
    float hands=clockHand(rotate2d(axle,1.18),.318,.022,blur*1.21);
    hands=max(hands,clockHand(rotate2d(axle,-.570),.514,.015,blur*1.26));
    float stop=t-6.35;
    float seconds=min(0.,stop)+.24*sin(17.*max(0.,stop))*exp(-5.*max(0.,stop));
    float2 needle=rotate2d(axle-.004,-.10472*seconds);
    float sweep=strip(needle.x,.0067,blur*1.11)*strip(needle.y+.197,.349,blur);
    sweep=max(sweep,strip(length(needle-float2(0,.156))-.025,.007,blur*1.39));
    hands=max(hands,max(sweep,soft(length(axle)-.038,blur)));
    through=1.-.105*soft(r-.603,.024);
    return saturate(1.-(1.-iron)*(1.-hands));
}
// The clock only interrupts the low sun coming through the broken canopy.
// A sliver of light is visible above the lintel and below the sill.
float landing(float2 p,float t){
    float b=p.y-.312*p.x+.115-.045*t;
    float side=p.x+.185*p.y-.013*t;
    float beam=strip(b,.383,.047)+.61*strip(b+.56,.032,.044)+.81*strip(b-.542,.018,.027);
    float frame=strip(b+.335,.026,.014);
    frame=max(frame,strip(b+.292,.005,.012));
    frame=max(frame,strip(side-.198,.038,.023));
    frame=max(frame,strip(side-1.63,.021,.014));
    frame=max(frame,strip(b-.372,.008,.013));
    float cable=strip(p.y-.038-.428*p.x+.164*p.x*p.x+.019*t,.0048,.024);
    return beam*(1.-.98*frame)*(1.-cable);
}

// A bird banks, then alternates a downstroke with a glide. Two curved, tapered
// wings share a shoulder but have different foreshortening and tip motion.
float swift(float2 q,float phase,float bank,float blur){
    q=rotate2d(q,bank);
    float side=q.x>0.?1.:-1.;
    float s=abs(q.x)*(1.+side*bank*.23);
    float elbow=.22*sin(phase)-.33;
    float tip=.48*sin(phase-.74)+.04;
    float axis=elbow*s*(2.-s)+tip*s*s;
    float width=(.103+.057*sin(s*3.14159))*(1.-smoothstep(.18,.99,s));
    float wing=strip(q.y-axis,width,blur)*soft(s-.99,blur);
    float body=strip(length((q-float2(0,.048))*float2(1.,.45)),.116,blur);
    float tail=shaft(float2(abs(q.x),q.y),float2(0,.19),float2(.112,.365),.043,blur);
    return max(tail,max(body,wing));
}
float flight(float2 p,float t){
    float obscured=0.;
    // Reject outside the swept footprint first. The short symmetric exposure
    // tracks the actual wing pose at each sample, with no previous frame buffer.
    [loop]for(int i=0;i<5;i++){
        float id=i*1.;
        float seed=hash(float2(id,6.));
        float since=t-11.31-(id-2.)*.381;
        float speed=.49+.115*seed;
        float2 at=float2(.98-speed*since,.271-.205*since+.188*(seed-.5));
        float size=.111+.047*seed;
        float2 d=(p-at)/size;
        [branch]if(dot(d,d)<2.56){
            float penumbra=0.;
            [unroll]for(int k=-2;k<=2;k++){
                float dt=float(k)/60.;
                float age=since+dt;
                float2 q=d+float2(speed*dt,.205*dt-.035*sin(1.47*age+seed*11.))/size;
                float beat=(7.9+seed*1.2)*age+id*7.;
                float bank=-.69+.22*sin(age*1.72+id);
                float blur=.058+.107*seed+.035*saturate(age+.48);
                penumbra+=swift(q,beat,bank,blur)*(3.-abs(float(k)));
            }
            obscured+=(1.-obscured)*(penumbra/9.);
        }
    }
    return obscured;
}

// Light travels through both rows of a passing carriage. The step, jambs
// and straps are near the exit pane; people stand farther back in the aisle.
float3 platform(float2 p,float t,out float glow){
    float y=p.y-.166*(p.x-.89);
    float x=p.x+.83*(t-22.18)+.163*(y-.5);
    float nose=x-1.73;
    float head=exp2(-15.*nose*nose-8.*(y-.41)*(y-.41));
    float streak=exp2(-6.*nose*nose)*bar(y-.443,.016,.047);
    float tail=exp2(-19.*(x-4.94)*(x-4.94))*bar(y-.524,.082,.137);
    float cabin=(x-1.96)/.578;
    float id=floor(cabin);
    float lum=hash(float2(id,18.4));
    float2 q=float2((frac(cabin)-.5)*.578,y-.512);
    // Travel during exposure is a horizontal blur. The far jamb and
    // objects behind the glass have softer edges than the foreground.
    float pen=.024+.014*saturate(1.-p.x*.65)+.009*lum;
    float edge=box2(q,float2(.192,.245))-.013;
    float pane=soft(edge,pen);
    float oblique=box2(q-float2(.050,.03),float2(.182,.238))-.024;
    float other=soft(oblique,pen*1.7);
    float transom=strip(q.y+.177,.012,pen*.71);
    float frame=strip(q.x-.106,.012,pen);
    float grill=strip(q.y+.146,.0036,pen);
    float crosslight=(1.-transom)*(1.-frame)*(1.-grill)*(.16+.84*other);
    float silhouette=0.;
    [branch] if(id==1. || id==3. || id==4.){
        float face=id==3.?-1.:1.;
        float2 a=q-float2(.15*(lum-.58),-.047+.047*lum);
        a.x*=face;
        float2 skull=rotate2d(a,-.24);
        float crown=length(skull*float2(1.,.82))-.052;
        float jaw=box2(skull-float2(.009,.029),float2(.023,.023))-.014;
        float noseD=scar(skull,float2(.04,-.011),float2(.055,.017))-.007;
        float neck=scar(a,float2(-.025,.024),float2(-.047,.138))-.035;
        float coat=length(rotate2d(a-float2(-.042,.278),-.21)*float2(1.,.65))-.117;
        silhouette=soft(min(min(min(crown,noseD),jaw),min(coat,neck)),pen*1.61);
    }
    float2 loop=q-float2(-.095+.018*sin(t*3.+lum*9.),-.103);
    float strap=max(strip(loop.x,.005,pen)*soft(loop.y+.023,pen),strip(length(loop)-.027,.006,pen));
    float inside=windowAt(x,1.953,2.025,4.78,4.85);
    float falloff=1.-smoothstep(.216,.287,abs(q.x));
    float light=(pane*crosslight*(1.-silhouette)*(1.-strap)+.049*soft(edge-.018,.063))*inside*falloff;
    // Broken pillars between the train and the wall remain still.
    float station=p.x-.123*p.y;
    float bars=strip(station-.335,.042,.019)+strip(station-1.378,.026,.013);
    bars+=strip(station-1.42,.006,.011)+strip(p.y-.743-.074*p.x,.014,.012);
    float beam=(1.-saturate(bars))*(.71+.29*lum)*light;
    float3 interior=lerp(float3(3.95,1.64,.52),float3(3.15,.81,.193),lum);
    glow=.35*light+.28*head+.13*tail;
    return interior*beam+(1.-.89*saturate(bars))*
           (float3(.57,.89,1.24)*(head+.91*streak)+tail*float3(1.31,.142,.031));
}

// A partially occulted source visible through the same canopy. Integrate
// its two soft edges separately so the narrow cusps lose brightness, and
// filter the indirect spill over a wider angle than the sun's image.
float3 occultation(float2 p,float t,float leaves,out float haze,out float cover){
    float phase=t-31.07;
    float2 q=p-float2(1.094-.071*(t-28.),.499-.018*phase);
    q=float2(q.x*1.094+.187*q.y,q.y-.079*q.x);
    float2 offset=float2(.143*phase*(.46+.17*abs(phase)),.011+.022*phase);
    float disc=length(q);
    float shadow=length(q-offset);
    float r=.399;
    float blur=.015+.017*saturate(.5-.62*q.x+.4*q.y);
    float incident=soft(disc-r,blur);
    float occluder=soft(shadow-r+.020,blur*.71);
    cover=soft(shadow-r,.138);
    float penumbra=incident*(1.-occluder);
    float spill=exp2(-abs(disc-r)*14.)*smoothstep(r-.08,r+.075,shadow);
    float2 w=float2(1.39*p.x+.13*phase,4.1*p.y+.82*p.x+.097*phase);
    float clouds=cell(w)*.52+cell(w*2.6+17.)*.24+cell(w*6.7-3.)*.089;
    float air=lerp(.39,1.,smoothstep(-.48,.27,clouds+.12));
    // The iron mullions and a hanging cable occlude even the brilliant edge.
    float barY=p.y+.372*p.x-.767+.021*phase;
    float mullion=strip(barY+.249,.034,.014)+strip(barY+.182,.008,.016);
    mullion+=strip(barY-.362,.032,.031)+strip(p.x+.126*p.y-1.284+.034*phase,.018,.019);
    float trans=(1.-.95*saturate(mullion))*(1.-.69*leaves);
    float flame=(penumbra+.29*spill)*air;
    haze=(.43*spill+.32*exp2(-abs(disc-r)*6.))*air*(.21+.79*trans);
    float3 solarColor=lerp(float3(4.4,.57,.103),float3(8.65,3.07,.76),
                            saturate(air-.66*q.y+.36*q.x));
    return solarColor*(flame*trans);
}
