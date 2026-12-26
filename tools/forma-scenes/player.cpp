// Standalone renderer and offline timestamp probe for the Forma scene design study.
#define NOMINMAX
#include <d3d11.h>
#include "theme.h"
#include <wrl/client.h>
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdio>
#include <memory>
#include <cstdlib>
#include <vector>
#include <string>
#include <stdexcept>
#include <fstream>
#include <io.h>
#include <fcntl.h>
#pragma comment(lib, "d3d11.lib")

using Microsoft::WRL::ComPtr;
using namespace std;
void check(HRESULT hr) {
    if (FAILED(hr)) { fprintf(stderr,"HRESULT 0x%08x\n", (unsigned)hr); throw runtime_error("Direct3D"); }
}
ComPtr<ID3D11Device> dev;
ComPtr<ID3D11DeviceContext> ctx;
#include ".build/vertex.h"
#include ".build/resolve.h"
#include ".build/background.h"
#include ".build/light.h"
#include ".build/cached.h"
#include ".build/reference.h"
#include ".build/mirrorCached.h"
#include ".build/mirrorReference.h"
template<size_t n> ComPtr<ID3D11PixelShader> ps(const BYTE(&code)[n]){
    ComPtr<ID3D11PixelShader> shader;
    check(dev->CreatePixelShader(code,n,nullptr,&shader));
    return shader;
}
struct Target {
    unsigned w,h;
    ComPtr<ID3D11Texture2D> tex;
    ComPtr<ID3D11RenderTargetView> rtv;
    ComPtr<ID3D11ShaderResourceView> srv;
    Target(unsigned w,unsigned h,int light=0):w(w),h(h) {
        D3D11_TEXTURE2D_DESC d{};
        d.Width=w; d.Height=h; d.MipLevels=d.ArraySize=d.SampleDesc.Count=1;
        d.Format=(light==1||light==2)?DXGI_FORMAT_R16G16B16A16_FLOAT:DXGI_FORMAT_B8G8R8A8_UNORM;
        d.BindFlags=D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
        if(light==2||light==3){ d.MiscFlags=D3D11_RESOURCE_MISC_GENERATE_MIPS; d.MipLevels=5; }
        check(dev->CreateTexture2D(&d,nullptr,&tex));
        check(dev->CreateRenderTargetView(tex.Get(),nullptr,&rtv));
        check(dev->CreateShaderResourceView(tex.Get(),nullptr,&srv));
    }
};
struct Stamp {
    ComPtr<ID3D11Query> q;
    Stamp(D3D11_QUERY kind=D3D11_QUERY_TIMESTAMP) {
        D3D11_QUERY_DESC d{kind,0}; check(dev->CreateQuery(&d,&q));
    }
    void mark(){ctx->End(q.Get());}
    template<class T> T get() {
        T v{}; HRESULT hr;
        do {
            hr=ctx->GetData(q.Get(),&v,sizeof(T),D3D11_ASYNC_GETDATA_DONOTFLUSH);
            if(hr==S_FALSE) Sleep(1);
        } while(hr==S_FALSE);
        check(hr); return v;
    }
};
struct Pair { Stamp a,b; };
void report(const char* label,vector<double> a){
    sort(a.begin(),a.end());
    auto p=[&](double q){return a[size_t(ceil(q*a.size()))-1];};
    printf("%s,%zu,%.4f,%.4f,%.4f,%.4f\n",label,a.size(),p(.50),p(.95),p(.99),a.back());
}
#include "viewer.h"
#include "mesh_pass.h"
#include ".build/joinViews.h"
#include ".build/stonePS.h"
#include ".build/reliefPS.h"
int wmain(int argc,wchar_t** argv) try {
    winrt::init_apartment();
    SetProcessDPIAware();
    SetConsoleOutputCP(CP_UTF8);
    DWORD procs[2];
    if(argc<=2 && GetConsoleProcessList(procs,2)==1 && GetConsoleWindow()) ShowWindow(GetConsoleWindow(),SW_HIDE);
    wchar_t exe[4096]{};
    GetModuleFileNameW(nullptr,exe,4096);
    const auto path=argc>1?std::filesystem::absolute(argv[1]):std::filesystem::path(exe).parent_path()/L"themes/wall.json";
    Theme theme=Theme::read(path);
    const int unit=2*clamp(int(.45f*min(GetSystemMetrics(SM_CXSCREEN)/16.f,GetSystemMetrics(SM_CYSCREEN)/9.f)),4,120);
    const unsigned w=argc>3?_wtoi(argv[3]):unit*16, h=argc>4?_wtoi(argv[4]):unit*9;
    string mode=argc>2?winrt::to_string(argv[2]):"view";
    const bool pipe=(argc==8&&std::wstring_view(argv[7])==L"-"&&(mode=="titles"||mode=="cached"||mode=="reference"));
    if(mode=="check"){puts("Theme OK");return 0;}
    require(w>=64&&w<=4096&&h>=64&&h<=4096,"Invalid resolution");
    require(mode=="view"||mode=="smoke"||mode=="bench"||mode=="cached"||mode=="reference"||mode=="titles","Unknown mode");
    D3D_FEATURE_LEVEL level{};
    check(D3D11CreateDevice(nullptr,D3D_DRIVER_TYPE_HARDWARE,nullptr,D3D11_CREATE_DEVICE_BGRA_SUPPORT,nullptr,0,
        D3D11_SDK_VERSION,&dev,&level,&ctx));
    ComPtr<IDXGIDevice> dx; ComPtr<IDXGIAdapter> ad; DXGI_ADAPTER_DESC desc{};
    check(dev.As(&dx)); check(dx->GetAdapter(&ad)); check(ad->GetDesc(&desc));
    if(!pipe) printf("%ls, %ux%u, feature level %x\n",desc.Description,w,h,(unsigned)level);
    ComPtr<ID3D11VertexShader> vs;
    check(dev->CreateVertexShader(vsBytes,sizeof vsBytes,nullptr,&vs));
    auto cloud=ps(lightBytes), cached=ps(cachedBytes);
    ComPtr<ID3D11PixelShader> full,fullMirror;
    if(mode=="bench"||mode=="reference"){full=ps(referenceBytes);fullMirror=ps(mirrorReferenceBytes);}
    auto mirror=ps(mirrorCachedBytes);
    D3D11_SAMPLER_DESC sd{}; sd.Filter=D3D11_FILTER_MIN_MAG_MIP_LINEAR;
    sd.AddressU=sd.AddressV=sd.AddressW=D3D11_TEXTURE_ADDRESS_CLAMP;
    sd.MaxLOD=D3D11_FLOAT32_MAX; sd.MaxAnisotropy=1; sd.ComparisonFunc=D3D11_COMPARISON_NEVER;
    ComPtr<ID3D11SamplerState> sampler; check(dev->CreateSamplerState(&sd,&sampler));
    ComPtr<ID3D11Buffer> cb; D3D11_BUFFER_DESC bd{};
    bd.ByteWidth=sizeof(Uniforms); bd.BindFlags=D3D11_BIND_CONSTANT_BUFFER; bd.Usage=D3D11_USAGE_DYNAMIC;
    bd.CPUAccessFlags=D3D11_CPU_ACCESS_WRITE;
    check(dev->CreateBuffer(&bd,nullptr,&cb));
    ComPtr<ID3D11Buffer> geometry;
    bd.ByteWidth=sizeof(theme.solids);bd.CPUAccessFlags=0;bd.Usage=D3D11_USAGE_DEFAULT;
    check(dev->CreateBuffer(&bd,nullptr,&geometry));
    auto upload=[&](){ctx->UpdateSubresource(geometry.Get(),0,nullptr,theme.solids.data(),0,0);};
    upload();
    ctx->PSSetConstantBuffers(1,1,geometry.GetAddressOf());
    ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    ctx->VSSetShader(vs.Get(),nullptr,0);
    ctx->PSSetSamplers(0,1,sampler.GetAddressOf());
    ctx->PSSetConstantBuffers(0,1,cb.GetAddressOf());
    Target out(w,h), sky[2]={{(w+3)/4,(h+3)/4,true},{(w+3)/4,(h+3)/4,true}};
    Target lake((w+1)/2,(h+3)/4,2);
    Target sceneColor(w,h),ink(w,h);
    TypeLayer type(ink);
    unique_ptr<Target> ivy,canopy,material;
    auto stone=ps(stonePSBytes),relief=ps(reliefPSBytes);
    auto resolve=ps(resolveBytes), background=ps(backgroundBytes);
    array<unique_ptr<Target>,5> ring;
    array<int,5> rendered={-1,-1,-1,-1,-1};
    auto joinViews=ps(joinBytes);
    unique_ptr<MeshPass> mesh;
    unique_ptr<Target> outgoing,incoming;
    auto prepare=[&]{
        if(theme.relief){
            // Reload can change the material seed even at the same resolution.
            material.reset();
            for(auto& layer:ring)layer.reset();
            ivy.reset();
            if(!canopy){
                Target alpha(2048,1152);
                { TypeLayer foliage(alpha);
                  Growth plant(foliage.canvas.Get(),foliage.brush.Get(),float(alpha.w),float(alpha.h),true); }
                canopy=make_unique<Target>(alpha.w,alpha.h,3);
                ctx->CopySubresourceRegion(canopy->tex.Get(),0,0,0,0,alpha.tex.Get(),0,nullptr);
                ctx->GenerateMips(canopy->srv.Get());
            }
        }else{
            material.reset();canopy.reset();
            for(auto& layer:ring)if(!layer)layer=make_unique<Target>(w,h);
            if(!ivy){
                ivy=make_unique<Target>(w,h);
                TypeLayer foliage(*ivy);
                Growth plant(foliage.canvas.Get(),foliage.brush.Get(),float(w),float(h));
            }
        }
        if(!theme.sequence.empty()){
            if(!mesh){
                mesh=make_unique<MeshPass>(w,h);
                outgoing=make_unique<Target>(w,h);incoming=make_unique<Target>(w,h);
            }
            mesh->prepare(theme);
        } else {mesh.reset();outgoing.reset();incoming.reset();}
    };
    prepare();
    auto control=[&](float place,float progress=0,float other=0) {
        if(mesh){
            Views c{};c.show={place,progress,other};mesh->upload(c);
        } else {
            ID3D11Buffer* none=nullptr;ctx->PSSetConstantBuffers(2,1,&none);
        }
    };
    auto setTime=[&](int frame){
        auto u=theme.sample(w,h,frame);
        D3D11_MAPPED_SUBRESOURCE map{};
        check(ctx->Map(cb.Get(),0,D3D11_MAP_WRITE_DISCARD,0,&map));
        memcpy(map.pData,&u,sizeof u);ctx->Unmap(cb.Get(),0);
    };
    auto draw=[&](Target& t, ID3D11PixelShader* shader,int frame) {
        D3D11_VIEWPORT vp{0,0,float(t.w),float(t.h),0,1};
        ctx->RSSetViewports(1,&vp);
        ctx->OMSetRenderTargets(1,t.rtv.GetAddressOf(),nullptr);
        setTime(frame);
        ctx->PSSetShader(shader,nullptr,0); ctx->Draw(3,0);
    };
    int last=-10;
    auto vista=[&](int frame,bool reuse,Target& film,int index) {
        const int place=index<0?0:theme.sequence[index].place;
        control(float(place));

        ctx->PSSetConstantBuffers(1,1,geometry.GetAddressOf());
        ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx->VSSetShader(vs.Get(),nullptr,0);
        ctx->PSSetSamplers(0,1,sampler.GetAddressOf());
        ctx->PSSetConstantBuffers(0,1,cb.GetAddressOf());
        ctx->VSSetConstantBuffers(0,1,cb.GetAddressOf());
        ID3D11ShaderResourceView* empty[3]={};
        if(place>2){
            setTime(frame);
            mesh->draw(theme,index,frame/60.f,vs.Get());
        } else if(place==1){
            const float black[4]={0,0,0,1};ctx->ClearRenderTargetView(sceneColor.rtv.Get(),black);
        } else {
            int n=frame/4;
            if(reuse && n!=last) {
                if(n!=last+1) draw(sky[n&1],cloud.Get(),4*n);
                draw(sky[1-(n&1)],cloud.Get(),4*n+4);
                last=n;
            }
            ctx->OMSetRenderTargets(0,nullptr,nullptr);
            ID3D11ShaderResourceView* views[]={sky[n&1].srv.Get(),sky[1-(n&1)].srv.Get()};
            if(reuse) ctx->PSSetShaderResources(0,2,views);
            draw(lake,reuse?mirror.Get():fullMirror.Get(),frame);
            ctx->OMSetRenderTargets(0,nullptr,nullptr);
            ctx->GenerateMips(lake.srv.Get());
            ctx->PSSetShaderResources(2,1,lake.srv.GetAddressOf());
            draw(sceneColor,reuse?cached.Get():full.Get(),frame);
            ctx->PSSetShaderResources(0,3,empty);
        }
        ctx->OMSetRenderTargets(0,nullptr,nullptr);
        ID3D11ShaderResourceView* layers[]={place>2?mesh->supersample->srv.Get():sceneColor.srv.Get(),nullptr,ivy->srv.Get()};
        ctx->PSSetShaderResources(3,3,layers);
        draw(film,background.Get(),frame);
        ctx->PSSetShaderResources(3,3,empty);
    };
    auto backdrop=[&](int frame,bool reuse,Target& film){
        if(!mesh){vista(frame,reuse,film,-1);return;}
        float t=frame/60.f;
        int i=0;
        constexpr float half=.49f;
        while(i+1<theme.sequence.size()&&theme.sequence[i+1].at+half<=t)++i;
        if(i+1==theme.sequence.size()||t<=theme.sequence[i+1].at-half){
            vista(frame,reuse,film,i);
            return;
        }
        float p=(t-theme.sequence[i+1].at+half)/(2*half);
        vista(frame,reuse,*outgoing,i);
        vista(frame,reuse,*incoming,i+1);
        control(float(theme.sequence[i].place),p,float(theme.sequence[i+1].place));
        ctx->OMSetRenderTargets(0,nullptr,nullptr);
        ctx->PSSetShaderResources(3,1,outgoing->srv.GetAddressOf());
        ctx->PSSetShaderResources(11,1,incoming->srv.GetAddressOf());
        draw(film,joinViews.Get(),frame);
        ID3D11ShaderResourceView* none=nullptr;
        ctx->PSSetShaderResources(3,1,&none);
        ctx->PSSetShaderResources(11,1,&none);
    };
    auto render=[&](int frame,bool reuse) {
        // Cache keys include the absolute sample, not the playback direction. On
        // ordinary playback we need just one new render. No prior scene survives a reload.
        int end=int(ceil(theme.duration()*60));
        frame=clamp(frame,0,end);
        if(theme.relief){
            // A fixed camera permits reuse of the full-resolution surface at any time.
            // The glyph field and incident light are evaluated at the current sample only.
            ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx->VSSetShader(vs.Get(),nullptr,0);
            ctx->PSSetSamplers(0,1,sampler.GetAddressOf());
            ctx->PSSetConstantBuffers(0,1,cb.GetAddressOf());
            if(!material){
                material=make_unique<Target>(w,h,1);
                draw(*material,stone.Get(),0);
            }
            ctx->OMSetRenderTargets(0,nullptr,nullptr);
            ID3D11ShaderResourceView* mats[]={material->srv.Get(),ink.srv.Get(),canopy->srv.Get()};
            ctx->PSSetShaderResources(3,3,mats);
            draw(out,relief.Get(),frame);
            ID3D11ShaderResourceView* clear[3]{};
            ctx->PSSetShaderResources(3,3,clear);
            return;
        }
        ID3D11ShaderResourceView* views[5]{};
        for(int i=0;i<5;i++){
            int f=clamp(frame+i-2,0,end),slot=f%5,key=f*2+int(reuse);
            if(rendered[slot]!=key){
                backdrop(f,reuse,*ring[slot]);rendered[slot]=key;
            }
            views[i]=ring[slot]->srv.Get();
        }
        ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        ctx->VSSetShader(vs.Get(),nullptr,0);
        ctx->PSSetSamplers(0,1,sampler.GetAddressOf());
        ctx->PSSetConstantBuffers(0,1,cb.GetAddressOf());
        ctx->OMSetRenderTargets(0,nullptr,nullptr);
        ctx->PSSetShaderResources(6,5,views);
        ctx->PSSetShaderResources(4,1,ink.srv.GetAddressOf());
        control(mesh?3.f:0.f);
        draw(out,resolve.Get(),frame);
        ID3D11ShaderResourceView* clear[8]{};
        ctx->PSSetShaderResources(4,7,clear);
    };
    auto present=[&](int frame,bool guides,bool words){
        type.paint(theme,frame/60.f,guides,words);
        render(frame,true);
    };
    if(mode=="view"||mode=="smoke") {
        return show(path,theme,out,type,present,[&](){last=-10;rendered.fill(-1);upload();prepare();},mode=="smoke");
    }
    if(mode!="bench"){
        unsigned count=argc>5?_wtoi(argv[5]):1, at=argc>6?_wtoi(argv[6]):0;
        if(!count||count>3600||at>60000) throw runtime_error("invalid frame range");
        D3D11_TEXTURE2D_DESC d{}; out.tex->GetDesc(&d); d.Usage=D3D11_USAGE_STAGING;
        d.CPUAccessFlags=D3D11_CPU_ACCESS_READ; d.BindFlags=0;
        ComPtr<ID3D11Texture2D> staging; check(dev->CreateTexture2D(&d,nullptr,&staging));
        require(pipe||uint64_t(w)*h*4*count<=uint64_t(16)*1024*1024*1024,"Use a shorter capture or smaller dimensions");
        ofstream file;
        if(pipe) require(_setmode(_fileno(stdout),_O_BINARY)!=-1,"No binary stdout");
        else {
            require(!std::filesystem::exists(mode+".bgra"),"Output file exists. Use a fresh working directory");
            file.open(mode+".bgra",ios::binary);
        }
        type.paint(theme,0,false,false);
        for(unsigned i=0;i<count;i++) {
            if(mode=="titles") type.paint(theme,(at+i)/60.f,false,true);
            render(at+i,mode!="reference");
            ctx->OMSetRenderTargets(0,nullptr,nullptr);
            ctx->CopyResource(staging.Get(),out.tex.Get());
            D3D11_MAPPED_SUBRESOURCE map{};
            check(ctx->Map(staging.Get(),0,D3D11_MAP_READ,0,&map));
            bool success=true;
            if(map.RowPitch==w*4) {
                size_t bytes=size_t(w)*h*4;
                if(pipe)success=fwrite(map.pData,1,bytes,stdout)==bytes;
                else file.write((const char*)map.pData,bytes);
            } else for(unsigned j=0;j<h;j++){
                auto* row=(const char*)map.pData+j*map.RowPitch;
                if(pipe) success=success&&fwrite(row,1,w*4,stdout)==w*4;
                else file.write(row,w*4);
            }
            ctx->Unmap(staging.Get(),0);
            require(success&&(pipe||file.good()),"Error writing dump");
        }
        return 0;
    }
    type.paint(theme,0,false,false);
    constexpr int chunk=32;
    array<Pair,chunk> times;
    Stamp range(D3D11_QUERY_TIMESTAMP_DISJOINT);
    vector<double> samples[2],refresh,hit;
    for(int i=0;i<32;i++) render(i,true);
    // Alternate the order of identical time spans. No CPU readback in the GPU ranges.
    for(int j=0;j<16;j++) for(int k=0;k<2;k++) {
        if(theme.relief&&k)continue;
        bool reuse=theme.relief||(k+j)%2;
        render(j*(theme.doom?156:chunk),reuse);
        ctx->Begin(range.q.Get());
        for(int i=0;i<chunk;i++){
            const int position=j*(theme.doom?156:chunk)+i+1;
            if(theme.relief)type.paint(theme,position/60.f,false,true);
            times[i].a.mark(); render(position,reuse); times[i].b.mark();
        }
        range.mark(); ctx->Flush();
        auto r=range.get<D3D11_QUERY_DATA_TIMESTAMP_DISJOINT>();
        if(r.Disjoint||!r.Frequency) throw runtime_error("Unreliable timestamp interval");
        for(int i=0;i<chunk;i++){
            auto a=times[i].a.get<UINT64>(), b=times[i].b.get<UINT64>();
            auto ms=double(b-a)*1000./r.Frequency;
            samples[reuse].push_back(ms);
            if(reuse) ((i+3)%4?hit:refresh).push_back(ms);
        }
    }
    printf("mode,n,p50_ms,p95_ms,p99_ms,max_ms\n");
    if(theme.relief){report("relief_lit",samples[1]);return 0;}
    report("reference",samples[0]); report("cached",samples[1]);
    report("refresh",refresh); report("reuse",hit);
    return 0;
} catch(...){
    auto message=problem();
    if(__argc<=2) MessageBoxW(nullptr,message.c_str(),L"Forma Scene",MB_ICONERROR);
    fprintf(stderr,"%s\\n",winrt::to_string(message).c_str());
    return 1;
}
