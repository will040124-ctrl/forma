// Native pass for the GPUI-owned D3D11 device. No swap chain, file access,
// worker thread or independent clock. All borrowed strings expire on return.
#define NOMINMAX
#include <d3d11_1.h>
#include <d2d1.h>
#include <dwrite_1.h>
#include <wrl/client.h>
#include <memory>
#include <utility>
#include "theme.h"
#include "vertex.h"
#include "stonePS.h"
#include "reliefPS.h"
#include "light.h"
#include "mirrorCached.h"
#include "spacePS.h"
#include "stageComposite.h"
#include <cstring>
using namespace std;
using Microsoft::WRL::ComPtr;
static void check(HRESULT hr){winrt::check_hresult(hr);}
#include "growth.h"
#include "lettering.h"

namespace {
enum class Script : uint32_t { Pen, English, Shaped };
struct Row {
    const wchar_t* text;
    const float* stamps;
    Script script;
    uint32_t len, index;
    float start, end, release;
    const Lettering::PenMark* marks;
    uint32_t count,split,voice,stamped;
    float anchor,accent;
};
struct Curve {uint32_t verb;float xy[6];};
static_assert(sizeof(Curve)==28);
static_assert(sizeof(wchar_t)==2);
static_assert(sizeof(Row)==48+3*sizeof(void*));
struct Camera { V4 bounds, clip, display; };
static_assert(sizeof(Camera)==48 && sizeof(Uniforms)==7*16);
struct Texture {
    ComPtr<ID3D11Texture2D> image;
    ComPtr<ID3D11RenderTargetView> target;
    ComPtr<ID3D11ShaderResourceView> view;
    Texture(ID3D11Device* d, UINT w, UINT h, bool high=false, bool mips=false){
        D3D11_TEXTURE2D_DESC desc{};
        desc.Width=w;desc.Height=h;desc.ArraySize=desc.SampleDesc.Count=1;
        desc.MipLevels=mips?5:1;
        desc.Format=high?DXGI_FORMAT_R16G16B16A16_FLOAT:DXGI_FORMAT_B8G8R8A8_UNORM;
        desc.BindFlags=D3D11_BIND_RENDER_TARGET|D3D11_BIND_SHADER_RESOURCE;
        if(mips)desc.MiscFlags=D3D11_RESOURCE_MISC_GENERATE_MIPS;
        check(d->CreateTexture2D(&desc,nullptr,&image));
        check(d->CreateRenderTargetView(image.Get(),nullptr,&target));
        check(d->CreateShaderResourceView(image.Get(),nullptr,&view));
    }
};

struct Pen {
    ComPtr<ID2D1RenderTarget> paper;
    ComPtr<ID2D1SolidColorBrush> ink,hidden;
    Pen(ID2D1Factory* f,Texture& t){
        ComPtr<IDXGISurface> surface; check(t.image.As(&surface));
        auto props=D2D1::RenderTargetProperties(D2D1_RENDER_TARGET_TYPE_DEFAULT,
            D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM,D2D1_ALPHA_MODE_PREMULTIPLIED),96,96);
        check(f->CreateDxgiSurfaceRenderTarget(surface.Get(),&props,&paper));
        check(paper->CreateSolidColorBrush(D2D1::ColorF(0xffffff),&ink));
        check(paper->CreateSolidColorBrush(D2D1::ColorF(0,0.f),&hidden));
        paper->SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
    }
};

struct Inscription {
    wstring text;
    ComPtr<IDWriteTextLayout> layout;
    ComPtr<ID2D1SolidColorBrush> hidden,fresh;
    UINT first=0,last=0;
};

// These are registers, not pointers into a scene file. All configuration
// validation and timeline evaluation happen on the Rust side.
struct Look {
    V4 eye, sun, grade, weather, flags, projections;
    V4 fog, optics, ink, kind;
};
struct Score { Look from, to; V4 mix; };
struct Optical { V4 fog, optics, ink, kind, mix, inscriptionEye; };
struct RenderSize { UINT w,h,mw,mh; };
struct Counts { uint64_t bakes=0, inscriptions=0, lighting=0, presents=0; };
static_assert(sizeof(Score)==21*16 && sizeof(Optical)==6*16 && sizeof(Box)==32);
static_assert(sizeof(Counts)==32 && sizeof(RenderSize)==16);

struct Scenery {
    Texture sky, reflection;
    UINT sw,sh,rw,rh;
    // Only low-frequency sky radiance and prefiltered floor reflections
    // are rendered at lower resolution. All silhouettes remain pixel-sized.
    Scenery(ID3D11Device* d,UINT w,UINT h,UINT scale):
        sky(d,max(16u,w/scale),max(16u,h/scale),true),
        reflection(d,max(16u,w/scale),max(16u,h/(2*scale)),true,true),
        sw(max(16u,w/scale)),sh(max(16u,h/scale)),
        rw(max(16u,w/scale)),rh(max(16u,h/(2*scale))){}
};

struct Surface {
    array<Inscription,2> rows;
    UINT w,h,mw,mh;
    Texture lettering, base;
    Pen pen;
    unique_ptr<Texture> field, incoming;
    unique_ptr<Scenery> world;
    Score last{};
    float seed=-1.f, at=-1.f, layoutScale=-1.f, wind=-1.f;
    uint64_t revision=0;
    UINT active=0;
    bool inkValid=false, frameValid=false;
    Surface(ID3D11Device* d,ID2D1Factory* f,const RenderSize& size):
        w(size.w),h(size.h),mw(size.mw),mh(size.mh),
        lettering(d,w,h),base(d,w,h),pen(f,lettering){}
};

// The device context is borrowed from GPUI. Isolate *all* its state, including
// D2D's implicit bindings, even when a resource allocation or EndDraw fails.
struct ScopedState {
    ComPtr<ID3D11DeviceContext1> ctx;
    ComPtr<ID3DDeviceContextState> saved;
    ScopedState(ID3D11DeviceContext* raw,ID3DDeviceContextState* scratch){
        check(raw->QueryInterface(IID_PPV_ARGS(&ctx)));
        ctx->SwapDeviceContextState(scratch,&saved);
    }
    ~ScopedState(){ctx->ClearState();ctx->SwapDeviceContextState(saved.Get(),nullptr);}
};

// GPUI paints opaque rectangles before all other batches and records their
// stacking order in the depth buffer. A native pass must composite at the
// exact depth of its surface batch. Restoring the context only after a
// colour-only draw would already have overwritten those foreground controls.
struct HostTarget {
    ComPtr<ID3D11RenderTargetView> color;
    ComPtr<ID3D11DepthStencilView> depth;
    ComPtr<ID3D11DepthStencilState> depthState;
    ComPtr<ID3D11RasterizerState> rasterizer;
    UINT stencilRef=0;
    D3D11_VIEWPORT viewport{};
    explicit HostTarget(ID3D11DeviceContext* ctx){
        ctx->OMGetRenderTargets(1,&color,&depth);
        ctx->OMGetDepthStencilState(&depthState,&stencilRef);
        ctx->RSGetState(&rasterizer);
        UINT n=1;
        ctx->RSGetViewports(&n,&viewport);
        require(color.Get()&&n==1,"Missing GPUI render target or viewport");
    }
    void bind(ID3D11DeviceContext* ctx,const V4& bounds) const{
        auto [x,y,w,h]=bounds;
        D3D11_VIEWPORT region{x,y,w,h,viewport.MinDepth,viewport.MaxDepth};
        ctx->RSSetViewports(1,&region);
        ctx->RSSetState(rasterizer.Get());
        ctx->OMSetRenderTargets(1,color.GetAddressOf(),depth.Get());
        ctx->OMSetDepthStencilState(depthState.Get(),stencilRef);
    }
};

struct Station {
    Theme theme;
    Lettering letters;
    ComPtr<ID3D11Device> device;
    ComPtr<ID3DDeviceContextState> scratch;
    ComPtr<ID2D1Factory> factory;
    ComPtr<IDWriteFactory> fonts;
    ComPtr<ID3D11VertexShader> vertex;
    ComPtr<ID3D11PixelShader> stone,light,atmosphere,water,space,composite;
    ComPtr<ID3D11SamplerState> sampler;
    ComPtr<ID3D11BlendState> blend;
    ComPtr<ID3D11Buffer> constants, camera, optics, geometry;
    array<Box,64> layout{};
    UINT solids=0;
    Counts counts;
    unique_ptr<Surface> surface;
    unique_ptr<Texture> foliage;

    Station(ID3D11Device* d,const char* json,size_t length):
        theme(Theme::parse_json(string(json,length))),device(d){
        ComPtr<ID3D11Device1> advanced;check(device.As(&advanced));
        auto level=d->GetFeatureLevel();
        check(advanced->CreateDeviceContextState(0,&level,1,D3D11_SDK_VERSION,
            __uuidof(ID3D11Device),nullptr,&scratch));
        check(D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED,factory.GetAddressOf()));
        check(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED,__uuidof(IDWriteFactory),
            reinterpret_cast<IUnknown**>(fonts.GetAddressOf())));
        check(d->CreateVertexShader(vertexCode,sizeof vertexCode,nullptr,&vertex));
        check(d->CreatePixelShader(stonePSCode,sizeof stonePSCode,nullptr,&stone));
        check(d->CreatePixelShader(reliefPSCode,sizeof reliefPSCode,nullptr,&light));
        check(d->CreatePixelShader(stageCompositeCode,sizeof stageCompositeCode,nullptr,&composite));
        D3D11_SAMPLER_DESC sd{};sd.Filter=D3D11_FILTER_MIN_MAG_MIP_LINEAR;
        sd.AddressU=sd.AddressV=sd.AddressW=D3D11_TEXTURE_ADDRESS_CLAMP;
        sd.MaxLOD=D3D11_FLOAT32_MAX;sd.MaxAnisotropy=1;sd.ComparisonFunc=D3D11_COMPARISON_NEVER;
        check(d->CreateSamplerState(&sd,&sampler));
        D3D11_BLEND_DESC bd{};
        auto& b=bd.RenderTarget[0];b.BlendEnable=TRUE;
        b.SrcBlend=b.SrcBlendAlpha=D3D11_BLEND_ONE;
        b.DestBlend=b.DestBlendAlpha=D3D11_BLEND_INV_SRC_ALPHA;
        b.BlendOp=b.BlendOpAlpha=D3D11_BLEND_OP_ADD;
        b.RenderTargetWriteMask=D3D11_COLOR_WRITE_ENABLE_ALL;
        check(d->CreateBlendState(&bd,&blend));
        D3D11_BUFFER_DESC cb{};cb.BindFlags=D3D11_BIND_CONSTANT_BUFFER;
        cb.ByteWidth=sizeof(Uniforms);check(d->CreateBuffer(&cb,nullptr,&constants));
        cb.ByteWidth=sizeof(Camera);check(d->CreateBuffer(&cb,nullptr,&camera));
        cb.ByteWidth=sizeof(Optical);check(d->CreateBuffer(&cb,nullptr,&optics));
        cb.ByteWidth=sizeof(layout);check(d->CreateBuffer(&cb,nullptr,&geometry));
    }

    void ensureWorld(){
        if(space)return;
        check(device->CreatePixelShader(lightCode,sizeof lightCode,nullptr,&atmosphere));
        check(device->CreatePixelShader(mirrorCachedCode,sizeof mirrorCachedCode,nullptr,&water));
        check(device->CreatePixelShader(spacePSCode,sizeof spacePSCode,nullptr,&space));
    }

    // Shaped outlines are cached in design units and stay vector at any
    // resolution. Winding fill keeps the counters of the original font.
    void contour(const wchar_t* text,UINT len,const Curve* path,UINT n){
        require(len&&n,"Empty glyph outline");
        ComPtr<ID2D1PathGeometry> geometry;
        ComPtr<ID2D1GeometrySink> sink;
        check(factory->CreatePathGeometry(&geometry));
        check(geometry->Open(&sink));
        sink->SetFillMode(D2D1_FILL_MODE_WINDING);
        for(UINT i=0;i<n;++i){
            const auto& c=path[i];
            auto point=[&](UINT k){return D2D1_POINT_2F{c.xy[k]*100,c.xy[k+1]*100};};
            switch(c.verb){
                case 0:sink->BeginFigure(point(0),D2D1_FIGURE_BEGIN_FILLED);break;
                case 1:sink->AddLine(point(0));break;
                case 2:sink->AddQuadraticBezier(D2D1_QUADRATIC_BEZIER_SEGMENT{point(0),point(2)});break;
                case 3:sink->AddBezier(D2D1_BEZIER_SEGMENT{point(0),point(2),point(4)});break;
                case 4:sink->EndFigure(D2D1_FIGURE_END_CLOSED);break;
                default:require(false,"Unknown glyph command");
            }
        }
        check(sink->Close());
        letters.outlines.emplace(wstring(text,len),std::move(geometry));
    }
    // Import AnimCJK and Latin centre lines, never their fog or drop effects.
    void glyph(wchar_t ch,const float* xy,UINT count){
        if(traceOf(ch)||letters.cache.contains(ch))return;
        Lettering::Writing g;
        Lettering::Stroke path;
        for(UINT i=0;i<count;++i){
            Lettering::P p{xy[i*2]*100,xy[i*2+1]*100};
            if(!isfinite(p.x)){
                if(path.total>.01f){
                    g.length+=path.total+6;
                    g.lines.push_back(std::move(path));
                }
                path={};
                continue;
            }
            if(!path.nodes.empty()){
                float distance=Lettering::length(path.nodes.back(),p);
                if(distance<.05f)continue;
                path.total+=distance;
            }
            path.nodes.push_back(p);path.dist.push_back(path.total);
        }
        if(g.length>0)letters.cache.emplace(ch,std::move(g));
    }

    // Two cached inscriptions, one per course of concrete. Shape the complete
    // line before revealing a word so kerning and breaks never jump on a seek.
    void english(const Lyric& l,UINT row,float t,float release,float w,float h,float anchor,float accent){
        using namespace D2D1;
        auto& pen=surface->pen;
        auto* canvas=pen.paper.Get();
        auto& cache=surface->rows[row%2];
        auto& layout=cache.layout;
        UINT len=UINT(l.text.size());
        const DWRITE_TEXT_RANGE all{0,len};
        const float width=w*.722f,height=h*.202f;
        if(!layout || cache.text!=l.text){
            cache={};
            ComPtr<IDWriteTextFormat> fmt;
            check(fonts->CreateTextFormat(L"Bahnschrift",nullptr,DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,DWRITE_FONT_STRETCH_SEMI_CONDENSED,100,L"en-US",&fmt));
            check(fmt->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER));
            check(fmt->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER));
            check(fmt->SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP));
            check(fonts->CreateTextLayout(l.text.c_str(),len,fmt.Get(),width,height,&layout));
            ComPtr<IDWriteTextLayout1> shaped;
            layout.As(&shaped);
            auto setSize=[&](float size){
                check(layout->SetFontSize(size,all));
                if(shaped){
                    float gap=(len<15?.027f:.009f)*size;
                    check(shaped->SetCharacterSpacing(gap,gap,0,all));
                }
                DWRITE_TEXT_METRICS m{};
                check(layout->GetMetrics(&m));
                return m;
            };
            auto m=setSize(100);
            float fit=100.f*width/max(1.f,m.width);
            float size=min(h*.151f,fit*.992f);
            if(size<h*.076f && l.text.find(L' ')!=wstring::npos){
                // Start with a generous measure, then balance a two-line phrase
                // at word boundaries without inserting any synthetic line feeds.
                check(layout->SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP));
                size=min(.082f*h,fit*1.84f);
                m=setSize(size);
                if(m.lineCount==2){
                    float lo=width*.49f,hi=width;
                    for(int k=0;k<7;k++){
                        float mid=(lo+hi)*.5f;
                        check(layout->SetMaxWidth(mid));
                        check(layout->GetMetrics(&m));
                        if(m.lineCount>2 || m.width>mid)lo=mid;else hi=mid;
                    }
                    check(layout->SetMaxWidth(hi));
                }
            }
            for(int i=0;i<18;i++){
                m=setSize(max(.1f,size));
                if(m.height<=height && m.width<=width && m.lineCount<=2)break;
                size*=.92f;
            }
            check(canvas->CreateSolidColorBrush(ColorF(0,0.f),&cache.hidden));
            check(canvas->CreateSolidColorBrush(ColorF(0,1.f),&cache.fresh));
            cache.text=l.text;
        }
        auto upto=upper_bound(l.stamps.begin(),l.stamps.end(),t);
        UINT stop=UINT(upto-l.stamps.begin());
        if(!stop)return;
        float onset=l.stamps[stop-1];
        UINT start=UINT(lower_bound(l.stamps.begin(),upto,onset)-l.stamps.begin());
        if(cache.first!=start || cache.last!=stop){
            check(layout->SetDrawingEffect(nullptr,all));
            if(stop<len)check(layout->SetDrawingEffect(cache.hidden.Get(),{stop,len-stop}));
            check(layout->SetDrawingEffect(cache.fresh.Get(),{start,stop-start}));
            cache.first=start;cache.last=stop;
        }
        float fade=1-Lettering::smooth(release-.83f,release,t);
        float old=Lettering::smooth(l.end-.08f,l.end+.68f,t);
        float depth=1-.625f*old,powder=.89f*(1-old)*accent;
        const float next=stop<len?l.stamps[stop]:l.end;
        float cut=Lettering::smooth(0,clamp((next-onset)*.65f,.085f,.29f),t-onset);
        pen.ink->SetColor(ColorF(depth,powder,0.f,fade));
        cache.fresh->SetColor(ColorF(depth*(.66f+.34f*cut),powder*(.38f+.62f*cut),0.f,fade));
        float x=w*(anchor!=0.f?.49f+anchor*.058f:(row%2?.502f:.467f)),y=h*(l.area[1]+.5f*l.area[3]);
        auto origin=Point2F(x-layout->GetMaxWidth()*.5f,y-height*.5f);
        // The bed joint rises by 19 mm per metre in the wall coordinate frame.
        float angle=atanf(.019f*1.77778f*h/w)*57.29578f;
        canvas->SetTransform(Matrix3x2F::Rotation(angle,Point2F(x,y)));
        canvas->DrawTextLayout(origin,layout.Get(),pen.ink.Get(),D2D1_DRAW_TEXT_OPTIONS_NO_SNAP);
        canvas->SetTransform(Matrix3x2F::Identity());
    }

    void typeset(const Lyric& l,float t,float release,float w,float h){
        // Whole-line shaping keeps ligatures, surrogate pairs and RTL runs intact.
        using namespace D2D1;
        auto& pen=surface->pen;
        auto* canvas=pen.paper.Get();
        float width=w*min(.78f,l.area[2]), height=h*l.area[3];
        ComPtr<IDWriteTextFormat> fmt;
        check(fonts->CreateTextFormat(L"Segoe UI",nullptr,DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,DWRITE_FONT_STRETCH_NORMAL,100,L"zh-CN",&fmt));
        check(fmt->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER));
        check(fmt->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER));
        ComPtr<IDWriteTextLayout> layout;
        UINT len=UINT(l.text.size());
        check(fonts->CreateTextLayout(l.text.c_str(),len,fmt.Get(),width,height,&layout));
        float size=min(h*.126f,width/min(5.f,float(len)));
        for(int step=0;step<15;++step){
            check(layout->SetFontSize(size,{0,len}));
            DWRITE_TEXT_METRICS m{};check(layout->GetMetrics(&m));
            if(m.height<=height&&m.width<=width)break;
            size*=.84f;
        }
        float fade=1-Lettering::smooth(release-.83f,release,t);
        float old=Lettering::smooth(l.end-.08f,l.end+.68f,t);
        float y=h*(l.area[1]+l.area[3]*.5f)-height*.5f;
        float x=(l.area[0]+l.area[2]*.5f)*w-width*.5f;
        pen.ink->SetColor(ColorF(1-.625f*old,.93f*(1-old),0.f,fade));
        auto upto=upper_bound(l.stamps.begin(),l.stamps.end(),t);
        if(upto==l.stamps.begin())return;
        UINT stop=UINT(upto-l.stamps.begin());
        if(stop==len)canvas->DrawTextLayout({x,y},layout.Get(),pen.ink.Get());
        else {
            vector<DWRITE_HIT_TEST_METRICS> rects(len+2);
            UINT n=0;
            check(layout->HitTestTextRange(0,stop,x,y,rects.data(),UINT(rects.size()),&n));
            for(UINT i=0;i<n;++i){
                auto r=rects[i];
                canvas->PushAxisAlignedClip(RectF(r.left,r.top,r.left+r.width,r.top+r.height),
                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                canvas->DrawTextLayout({x,y},layout.Get(),pen.ink.Get());
                canvas->PopAxisAlignedClip();
            }
        }
    }

    void write(const Row& r,float t,bool reveal,float scale){
        if(!r.len||t>=r.release)return;
        float w=float(surface->w), h=float(surface->h);
        Lyric l{};
        l.start=r.start;l.end=r.end;l.text.assign(r.text,r.len);
        l.stamps.assign(r.stamps,r.stamps+r.len);
        l.area=r.index%2?V4{.178f,.493f,.62f,.184f}:V4{.132f,.247f,.62f,.188f};
        // Only use the authored composition when the real text matches.
        bool scored=r.index<theme.lyrics.size()&&theme.lyrics[r.index].text==l.text;
        if(scored)l.area=theme.lyrics[r.index].area;
        if(r.anchor!=0.f&&!r.voice)l.area[0]=.49f+r.anchor*.066f-.5f*l.area[2];
        if(r.voice==1)l.area=V4{.19f,.704f,.62f,.078f};
        if(r.voice>=2)l.area=V4{r.voice==2?.13f:.518f,.707f,.347f,.072f};
        l.area[1]=.14f+(l.area[1]-.14f)*scale;
        l.area[3]*=scale;
        if(!reveal)fill(l.stamps.begin(),l.stamps.end(),l.start-1);
        if(!r.voice&&r.script==Script::English){
            english(l,r.index,t,r.release,w,h,r.anchor,r.accent);return;
        }
        if(r.script==Script::Shaped){
            typeset(l,t,r.release,w,h);return;
        }
        letters.engrave(surface->pen.paper.Get(),surface->pen.ink.Get(),l,
            int(r.index),t,w,h,r.release,fonts.Get(),r.marks,r.count,r.split,r.voice,r.stamped!=0,surface->pen.hidden.Get(),r.accent);
    }

    static void target(ID3D11DeviceContext* ctx,Texture& dst,UINT w,UINT h,ID3D11PixelShader* shader){
        D3D11_VIEWPORT vp{0,0,float(w),float(h),0,1};
        ctx->RSSetViewports(1,&vp);
        ctx->OMSetRenderTargets(1,dst.target.GetAddressOf(),nullptr);
        ctx->PSSetShader(shader,nullptr,0);
        ctx->Draw(3,0);
        ctx->OMSetRenderTargets(0,nullptr,nullptr);
    }

    void illuminate(ID3D11DeviceContext* ctx,const Look& shot,V4 mix,V4 inscriptionEye,Texture& dst){
        auto& s=*surface;
        const bool exterior=shot.kind[0]==1.f;
        const bool bakedField=s.field && s.seed==shot.weather[3];
        const UINT w=exterior?s.w:s.mw,h=exterior?s.h:s.mh;
        Uniforms u{{float(w),float(h),shot.kind[3],0.f},shot.eye,shot.sun,shot.grade,
                   shot.weather,shot.flags,shot.projections};
        if(exterior)u.flags[0]=float(solids);
        const Optical fx{shot.fog,shot.optics,shot.ink,shot.kind,mix,inscriptionEye};
        ctx->UpdateSubresource(constants.Get(),0,nullptr,&u,0,0);
        ctx->UpdateSubresource(optics.Get(),0,nullptr,&fx,0,0);
        ctx->PSSetShaderResources(4,1,s.lettering.view.GetAddressOf());
        if(exterior){
            ensureWorld();
            if(!s.world){
                const UINT divisor=mix[2]<.5f?4:mix[2]>1.5f?2:3;
                s.world=make_unique<Scenery>(device.Get(),s.w,s.h,divisor);
            }
            auto& e=*s.world;
            target(ctx,e.sky,e.sw,e.sh,atmosphere.Get());
            ID3D11ShaderResourceView* maps[]={e.sky.view.Get(),e.sky.view.Get()};
            ctx->PSSetShaderResources(0,2,maps);
            target(ctx,e.reflection,e.rw,e.rh,water.Get());
            ctx->GenerateMips(e.reflection.view.Get());
            ctx->PSSetShaderResources(2,1,e.reflection.view.GetAddressOf());
            target(ctx,dst,s.w,s.h,space.Get());
        }else{
            if(!bakedField){
                if(!s.field)s.field=make_unique<Texture>(device.Get(),s.mw,s.mh,true);
                target(ctx,*s.field,s.mw,s.mh,stone.Get());
                s.seed=shot.weather[3];
                ++counts.bakes;
            }
            ctx->PSSetShaderResources(3,1,s.field->view.GetAddressOf());
            ctx->PSSetShaderResources(5,1,foliage->view.GetAddressOf());
            target(ctx,dst,s.w,s.h,light.Get());
        }
        ID3D11ShaderResourceView* clear[6]={};
        ctx->PSSetShaderResources(0,6,clear);
        ++counts.lighting;
    }

    void draw(ID3D11DeviceContext* ctx,const Camera& screen,const RenderSize& size,
              const Score& score,const Box* boxes,UINT n,float lyricTime,
              const Row* rows,UINT count,bool reveal,uint64_t revision){
        require(size.w&&size.h&&size.w<=4096&&size.h<=4096&&size.mw&&size.mh&&
                size.mw<=size.w&&size.mh<=size.h&&n<=layout.size(),"Invalid surface");
        auto supported=[](const Look& look){return look.kind[0]==0.f||look.kind[0]==1.f;};
        require(supported(score.from)&&supported(score.to),"Expected a solid surface");
        const HostTarget output(ctx);
        ScopedState restore(ctx,scratch.Get());
        const bool overlap=score.mix[0]>0.f&&score.mix[0]<1.f;
        const bool stoneVisible=score.from.kind[0]==0.f||(overlap&&score.to.kind[0]==0.f);
        if(!foliage&&stoneVisible){
            Texture layer(device.Get(),2048,1152);
            Pen pen(factory.Get(),layer);
            Growth branches(pen.paper.Get(),pen.ink.Get(),2048,1152,true);
            foliage=make_unique<Texture>(device.Get(),2048,1152,false,true);
            ctx->CopySubresourceRegion(foliage->image.Get(),0,0,0,0,layer.image.Get(),0,nullptr);
            ctx->GenerateMips(foliage->view.Get());
        }
        if(!surface||surface->w!=size.w||surface->h!=size.h){
            // Release all old-size render targets before allocating a whole
            // second set on a resize from one high-DPI monitor to another.
            surface.reset();
            surface=make_unique<Surface>(device.Get(),factory.Get(),size);
        }
        auto& s=*surface;
        if(s.mw!=size.mw||s.mh!=size.mh){
            s.mw=size.mw;s.mh=size.mh;s.field.reset();s.frameValid=false;
        }
        if(s.last.mix[2]!=score.mix[2])s.world.reset();
        if(!overlap){
            s.incoming.reset();
            if(stoneVisible)s.world.reset();
            else s.field.reset();
        }
        if(solids!=n||(n&&memcmp(boxes,layout.data(),n*sizeof(Box))!=0)){
            solids=n;
            if(n)memcpy(layout.data(),boxes,n*sizeof(Box));
            ctx->UpdateSubresource(geometry.Get(),0,nullptr,layout.data(),0,0);
            s.frameValid=false;
        }

        // A seek can change the pen without moving the light. Conversely an
        // idle hover must never re-rasterize the type, rebake stone or relight.
        if(!s.inkValid||s.active!=count||(count&&(s.revision!=revision||
                s.at!=lyricTime||s.layoutScale!=screen.display[3]))){
            auto* paper=s.pen.paper.Get();
            paper->BeginDraw();
            paper->Clear(D2D1::ColorF(0,0.f));
            for(UINT i=0;i<count;++i)write(rows[i],lyricTime,reveal,screen.display[3]);
            check(paper->EndDraw());
            s.inkValid=true;s.frameValid=false;s.at=lyricTime;s.active=count;
            s.revision=revision;s.layoutScale=screen.display[3];
            ++counts.inscriptions;
        }
        ctx->UpdateSubresource(camera.Get(),0,nullptr,&screen,0,0);
        ID3D11Buffer* registers[]={constants.Get(),geometry.Get(),camera.Get(),optics.Get()};
        ctx->PSSetConstantBuffers(0,4,registers);
        ctx->VSSetShader(vertex.Get(),nullptr,0);
        ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx->PSSetSamplers(0,1,sampler.GetAddressOf());
        if(!s.frameValid||memcmp(&score,&s.last,sizeof score)!=0||s.wind!=screen.display[2]){
            // The two shots have independent physical cameras. Project the pen
            // through a single interpolated camera so the same stroke lines up
            // even along a moving wipe. Space uses an unshifted title plane.
            auto penEye=[](const Look& look){
                return look.kind[0]==0.f ? look.eye : V4{0.f,1.5f,-1.f,1.f};
            };
            V4 eye=penEye(score.from);
            if(overlap){
                const V4 end=penEye(score.to);
                for(int i=0;i<4;++i)eye[i]=lerp(eye[i],end[i],score.mix[0]);
            }
            illuminate(ctx,score.from,score.mix,eye,s.base);
            if(overlap){
                if(!s.incoming)s.incoming=make_unique<Texture>(device.Get(),s.w,s.h);
                illuminate(ctx,score.to,score.mix,eye,*s.incoming);
            }
            s.last=score;s.frameValid=true;s.wind=screen.display[2];
        }
        output.bind(ctx,screen.bounds);
        ctx->OMSetBlendState(blend.Get(),nullptr,UINT_MAX);
        ID3D11ShaderResourceView* shots[]={s.base.view.Get(),overlap?s.incoming->view.Get():nullptr};
        ctx->PSSetShaderResources(6,2,shots);
        ctx->PSSetShader(composite.Get(),nullptr,0);
        ctx->Draw(3,0);
        ++counts.presents;
    }
};
}

extern "C" void* forma_station_open(ID3D11Device* device,const char* json,size_t size) noexcept {
    try {return new Station(device,json,size);} catch(...){return nullptr;}
}
extern "C" void forma_station_close(Station* s) noexcept {delete s;}
extern "C" bool forma_station_contour(Station* s,const wchar_t* text,UINT len,const Curve* path,UINT n) noexcept {
    try {s->contour(text,len,path,n);return true;}catch(...){return false;}
}
extern "C" bool forma_station_glyph(Station* s,uint16_t ch,const float* xy,UINT n) noexcept {
    try {s->glyph(ch,xy,n);return true;} catch(...){return false;}
}
extern "C" void forma_station_counts(const Station* s,Counts* dst) noexcept {
    *dst=s->counts;
}
extern "C" bool forma_station_draw(Station* s,ID3D11DeviceContext* ctx,const Camera* camera,
    const RenderSize* size,const Score* score,const Box* boxes,UINT count,
    float lyricTime,const Row* rows,UINT n,bool reveal,uint64_t revision) noexcept {
    try {s->draw(ctx,*camera,*size,*score,boxes,count,lyricTime,rows,n,reveal,revision);return true;}
    catch(...){
        // A failed draw may have left a D2D target open or exhausted the
        // memory budget midway through a transition. Allow a smaller retry.
        s->surface.reset();
        return false;
    }
}
