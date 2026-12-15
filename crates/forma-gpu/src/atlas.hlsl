// Prints a contour chart directly into GPUI's render target. The first three
// rows share the projected quad vertex shader from reels/stage.hlsl.
cbuffer Terrain : register(b2) {
    float4 screen;
    float4 rect;
    float4 crop;
    float4 camera; // centre, zoom, region count
    float4 detail; // daylight, detail blend (-1 for inset), transport time, playing region
    float4 regions[8];
    float4 tones[8];
    float4 hills[32];
};

float hash(int2 xy) {
    uint t=asuint(xy.x)*0x23a4375du ^ asuint(xy.y)*0x59d2f15du;
    t=(t^(t>>16))*0x7feb352du;
    t=(t^(t>>15))*0x846ca68bu;
    return float(t^(t>>16))*(1.0/4294967295.)-.5;
}
float noise(float2 p) {
    int2 i=(int2)floor(p);
    float2 f=frac(p);
    f=f*f*(3.-2.*f);
    return lerp(lerp(hash(i),hash(i+int2(1,0)),f.x),
                lerp(hash(i+int2(0,1)),hash(i+int2(1,1)),f.x),f.y);
}
// Matched by Shore::elevation in terrain.rs for exact pointer tests.
float relief(float2 uv) {
    float2 p=uv*float2(16,7.1)+float2(3.5,-2.8);
    float n=0., k=.56;
    [unroll] for(int i=0;i<5;i++) {
        n+=k*noise(p);
        p=p*1.64+float2(-p.y,p.x)*1.29+float2(16,-4);
        k*=.54;
    }
    return max(-.17,n);
}
float ridge(float v, float w, float thickness) {
    return 1.-smoothstep(w*thickness,w*(thickness+1.),abs(frac(v+.5)-.5));
}
float4 atlas_ps(float4 pos:SV_Position) : SV_Target {
    float2 local=(pos.xy-rect.xy)/rect.zw;
    float2 uv=(local-.5)/camera.z+camera.xy;
    float day=detail.x;
    float h=-2.;
    int id=0;
    [loop] for(int i=0;i<(int)camera.w;i++){
        float2 p=(uv-regions[i].xy)*regions[i].zw;
        float rr=dot(p,p);
        [branch] if(rr<=4.) {
            float z=.93-sqrt(rr);
            [unroll] for(int j=0;j<4;j++){
                float3 hill=hills[i*4+j].xyz;
                z=max(z,hill.z-1.28*length(p-hill.xy));
            }
            if(z>h){ h=z; id=i; }
        }
    }
    h=max(-.8,h+relief(uv));
    float focus=tones[id].w;
    float inset=detail.y<0.?1.:0.;
    float live=(id==detail.w)?1.:0.;
    float3 dye=tones[id].rgb;
    float2 chart=uv*float2(2.25,1.);
    float2 paper=pos.xy-rect.xy;
    float grain=hash(int2(paper));
    float clarity=saturate(detail.y)*(.55+.45*smoothstep(1.5,4.,camera.z));
    // Refine the interior at higher magnification without ever moving the coast.
    float2 rock=chart*float2(151,176);
    float fine=noise(rock)+.48*noise(rock*2.4)+.23*noise(rock*5.7);
    // Adjacent world-space octaves cross-fade instead of stretching a
    // screen-space texture in deep zoom.
    float octave=max(log2(camera.z)-1.,0.);
    float2 strata=rock*exp2(floor(octave));
    float grit=lerp(noise(strata),noise(2.*strata),smoothstep(0.,1.,frac(octave)));
    float above=h+.036*clarity*fine*smoothstep(0.,.14,h);
    float width=clamp(fwidth(h),.00001,.046);
    float3 ink=lerp(float3(.68,.88,.89),float3(.066,.198,.22),day);
    float3 deep=lerp(float3(.035,.085,.14),float3(.66,.825,.85),day);
    float3 shoal=lerp(float3(.075,.27,.33),float3(.844,.94,.9),day);
    float seaLevel=saturate(1.+1.38*h);
    float wash=noise(chart*4.)+.4*noise(chart*12.5);
    float3 sea=lerp(deep,shoal,seaLevel*seaLevel*.97)+wash*.046;
    float2 grid=uv*float2(12.,5.)+.5;
    float2 spacing=abs(frac(grid+.5)-.5)/max(fwidth(grid),.000001);
    float ticks=(1.-smoothstep(.15,.95,min(spacing.x,spacing.y)));
    float crosshair=1.-smoothstep(3.3,4.3,max(spacing.x,spacing.y));
    sea=lerp(sea,ink,ticks*(.072+.18*crosshair)*(1.-inset));
    // Bathymetric lines and a narrow travelling wave on the playing island.
    float echo=ridge(h*9.,width*9.,.12);
    sea=lerp(sea,ink,echo*.19*seaLevel*seaLevel*(1.-inset));
    sea+=focus*seaLevel*seaLevel*float3(.095,.075,.035);
    float crest=ridge(h*4.5+detail.z*.34,width*4.5,.8);
    sea+=crest*seaLevel*seaLevel*live*float3(.18,.17,.125);
    float3 sand=lerp(float3(.59,.80,.75),float3(1.,.975,.845),day);
    float3 base=lerp(float3(.073,.154,.19),float3(.99,.949,.79),day);
    // Height is sampled in world space. Filter strokes and lighting in pixels.
    float bands=above*8.0;
    float bw=max(fwidth(bands),.0001);
    float tier=(floor(bands)+smoothstep(1.-min(bw,.45),1.,frac(bands)))/8.;
    float level=saturate(.09+lerp(tier,above,.33)*1.04);
    float3 land=lerp(base,dye,level*(.78+day*.10+focus*.10));
    land=lerp(land,lerp(float3(.21,.41,.46),float3(1.,.97,.865),day),
              (.26+.42*day)*smoothstep(.56,1.15,above));
    float2 slope=float2(ddx(above),ddy(above))*rect.w*camera.z*.053;
    land+=clamp((slope.x+slope.y)*.084,-.088,.088);
    land=lerp(land,lerp(dye+.15,ink,day),ridge(bands,bw,.21)*(.33-.11*day));
    float terracing=ridge(bands*4.,bw*4.,.04)*smoothstep(1.7,3.8,camera.z);
    land=lerp(land,ink,terracing*.088);
    land+=.014*fine+.044*grit*clarity+.041*focus;
    // Preserve contrast behind the central titles of the islands.
    float2 site=(uv-regions[id].xy)*regions[id].zw;
    float title=(1.-smoothstep(.18,.74,length(site)))*(1.-saturate(detail.y))*(1.-inset);
    land=lerp(land,lerp(float3(.034,.094,.14),float3(.99,.964,.884),day),title*lerp(.46,.34,day));
    float3 col=lerp(sea,land,smoothstep(-width*.5,width*.5,h));
    float beach=(1.-smoothstep(width*.22,width*1.12+.006,abs(h)))*(1.-.6*inset);
    col=lerp(col,sand,beach*(.79+.14*day));
    float rim=1.-smoothstep(.25,1.65,abs(h/width+2.35));
    col=lerp(col,lerp(dye,float3(1.,.78,.39),live),rim*(.29+.62*focus));
    col+=grain*lerp(.024,.038,day);
    col-=.046*dot(local-.5,local-.5);
    float2 q=abs(paper-.5*rect.zw)-.5*rect.zw+screen.w;
    float2 d=max(q,0.); d*=d;
    float edge=sqrt(sqrt(dot(d,d)))+min(max(q.x,q.y),0)-screen.w;
    return float4(saturate(col),screen.z*saturate(.5-edge));
}
