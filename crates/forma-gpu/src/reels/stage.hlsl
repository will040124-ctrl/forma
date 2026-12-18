// GPUI uses b0/b1. All coordinates below are relative to the lyric card.
// camera = cut clock, transport, seed, take. motion = onset, bass, flip, local phase.
cbuffer Film : register(b2) {
    float4 screen;
    float4 rect;
    float4 crop;
    float4 camera;
    float4 motion;
    float4 words;
    float4 inks[4];
    // Signed shutter, destination plate (-1 for shorts), onset, stillness.
    float4 edit;
    float4 syllable; // centre xy, em in viewport heights (negative for MAD rings), note envelope
    float4 cinema; // current shot and phase, incoming shot and phase. Negative x disables the preview.
    float4 lens;   // transition progress, outgoing reel seconds, still mode, incoming reel seconds
};

#ifdef FORMA_CINEMA
Texture2D plate0 : register(t4);
Texture2D plate1 : register(t5);
Texture2D plate2 : register(t6);
SamplerState brush : register(s4);
#endif

#define TIME camera.y
#define SEED camera.z
#define HIT motion.x
#define ASPECT (rect.z / rect.w)
#define PX (1.0 / rect.w)
#define DARK inks[0].rgb
#define PAPER inks[1].rgb
#define BASE inks[2].rgb
#define SPOT inks[3].rgb
#define PI 3.14159265
#define TAU 6.28318531

float4 stage_vs(uint v: SV_VertexID) : SV_Position {
    float2 uv = float2(v==1 || v==4 || v==5, v==2 || v==3 || v==5);
    float2 a = max(crop.xy,rect.xy);
    float2 b = min(rect.xy+rect.zw,crop.xy+crop.zw);
    return float4(lerp(a,max(a,b),uv)/screen.xy*float2(2,-2)+float2(-1,1),0.5,1);
}
float2 local(float4 pos) {
    float2 p=(pos.xy-rect.xy)/rect.zw;
    if(motion.z>0.5) p.x=1-p.x;
    return p;
}
float4 pigment(float4 pos,float3 rgb) {
    // Continuous corners match the player card. The immersive view has radius zero.
    float2 q=abs(pos.xy-rect.xy-0.5*rect.zw)-0.5*rect.zw+screen.w;
    float2 outer=max(q,0);
    float2 d=outer*outer;
    float edge=sqrt(sqrt(dot(d,d)))+min(max(q.x,q.y),0)-screen.w;
    // ink alpha carries the lyric gain and the signed start of the subtitle
    // safe area. The latter is zero for instrumental shots and untranslated lines.
    float caption=inks[1].a;
    if(abs(caption)>0.) {
        float y=(pos.y-rect.y)/rect.w;
        float bottom=smoothstep(abs(caption)-.115,abs(caption)+.012,y);
        rgb=lerp(rgb,caption>0.?PAPER:DARK,.72*bottom*inks[0].a);
    }
    return float4(saturate(rgb),saturate(0.5-edge)*screen.z);
}
float hash(float2 x) {
    float3 v=frac(x.xyx*float3(0.1031,0.1030,0.0973));
    v+=dot(v,v.yzx+33.33);
    return frac((v.x+v.y)*v.z);
}
float noise(float2 p) {
    float2 ip=floor(p), f=frac(p);
    f=f*f*(3-2*f);
    return lerp(lerp(hash(ip),hash(ip+float2(1,0)),f.x),lerp(hash(ip+float2(0,1)),hash(ip+1),f.x),f.y);
}
float2 rotate(float2 p,float a) {
    float s,c; sincos(a,s,c);
    return float2(c*p.x-s*p.y,s*p.x+c*p.y);
}
float edgeIn(float d) { return saturate(0.5-d*rect.w); }
float sdBox(float2 p,float2 b) {
    float2 d=abs(p)-b;
    return length(max(d,0))+min(max(d.x,d.y),0);
}
float segment(float2 p,float2 a,float2 b) {
    float2 ab=b-a;
    return length(p-a-ab*saturate(dot(p-a,ab)/max(dot(ab,ab),1e-8)));
}
float2 scaled(float2 p) { return p*float2(ASPECT,1); }
float grain(float2 uv) {
    return (hash(floor(uv*rect.zw))-.5)*.77+(hash(floor(uv*rect.zw*.54))-.5)*.44;
}
float readability(float2 uv) {
    // A diffuse pool of light. Its weight follows the voice rather than
    // growing a rectangular mask when a new phrase enters the shot.
    float2 offset=scaled(uv-words.xy);
    float2 d=offset/(scaled(words.zw)+.185);
    return (1.-smoothstep(.45,1.38,length(d)))*inks[0].a;
}

#ifdef FORMA_CINEMA
// A note illuminates a surface in the scene, with its width derived from
// the projected em. Keep the envelope tied to the vocal even on heavy beats.
float sungLight() {
    float attack=saturate(.61*HIT+.39*edit.z);
    float power=.76+.32*attack+.28*saturate(motion.y);
    return lens.z>.5 ? 0. : saturate(1.46*syllable.w*power);
}
float sungBand(float distanceToRay,float spread) {
    float d=distanceToRay/(spread+.55*clamp(abs(syllable.z),.02,.18));
    return exp2(-d*d)*sungLight();
}
#endif
