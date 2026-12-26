#pragma once
#include "district.h"
#include ".build/buildingVS.h"
#include ".build/shadowVS.h"
#include ".build/highSky.h"
#include ".build/facades.h"
struct Views {
    V4 eye{},side{},up{},front{},light{},show{};
};
struct MeshPass {
    struct Asset {ComPtr<ID3D11Buffer> vb; UINT count=0;};
    struct Shadow {
        int index=-1;
        ComPtr<ID3D11Texture2D> texture;
        ComPtr<ID3D11DepthStencilView> depth;
        ComPtr<ID3D11ShaderResourceView> read;
    };
    static constexpr UINT extent=2048;
    array<Asset,9> assets;
    array<Shadow,2> shadows;
    ComPtr<ID3D11Buffer> camera;
    ComPtr<ID3D11VertexShader> model,light;
    ComPtr<ID3D11PixelShader> sky,material;
    ComPtr<ID3D11InputLayout> layout;
    ComPtr<ID3D11RasterizerState> raster;
    ComPtr<ID3D11SamplerState> pcf;
    ComPtr<ID3D11DepthStencilState> visible;
    ComPtr<ID3D11Texture2D> depth;
    unique_ptr<Target> supersample;
    ComPtr<ID3D11DepthStencilView> zbuf;
    unique_ptr<Target> reflection;
    ComPtr<ID3D11DepthStencilView> reflectionZ;
    static void viewport(UINT w,UINT h){
        D3D11_VIEWPORT vp{0,0,float(w),float(h),0,1};
        ctx->RSSetViewports(1,&vp);
    }
    MeshPass(UINT w,UINT h){
        check(dev->CreateVertexShader(buildingVSBytes,sizeof buildingVSBytes,nullptr,&model));
        check(dev->CreateVertexShader(shadowVSBytes,sizeof shadowVSBytes,nullptr,&light));
        sky=ps(highSkyBytes);material=ps(facadesBytes);
        D3D11_INPUT_ELEMENT_DESC fields[]={
            {"POSITION",0,DXGI_FORMAT_R32G32B32_FLOAT,0,0,D3D11_INPUT_PER_VERTEX_DATA,0},
            {"NORMAL",0,DXGI_FORMAT_R32G32B32_FLOAT,0,12,D3D11_INPUT_PER_VERTEX_DATA,0},
            {"TEXCOORD",0,DXGI_FORMAT_R32_FLOAT,0,24,D3D11_INPUT_PER_VERTEX_DATA,0}};
        check(dev->CreateInputLayout(fields,3,buildingVSBytes,sizeof buildingVSBytes,&layout));
        D3D11_RASTERIZER_DESC r{};r.FillMode=D3D11_FILL_SOLID;r.CullMode=D3D11_CULL_NONE;
        r.DepthClipEnable=TRUE;r.MultisampleEnable=FALSE;
        check(dev->CreateRasterizerState(&r,&raster));
        D3D11_SAMPLER_DESC sd{};
        sd.Filter=D3D11_FILTER_COMPARISON_MIN_MAG_LINEAR_MIP_POINT;
        sd.AddressU=sd.AddressV=sd.AddressW=D3D11_TEXTURE_ADDRESS_CLAMP;
        sd.ComparisonFunc=D3D11_COMPARISON_LESS_EQUAL;sd.MaxAnisotropy=1;
        check(dev->CreateSamplerState(&sd,&pcf));
        D3D11_DEPTH_STENCIL_DESC dsTest{};
        dsTest.DepthEnable=TRUE;dsTest.DepthWriteMask=D3D11_DEPTH_WRITE_MASK_ZERO;
        dsTest.DepthFunc=D3D11_COMPARISON_EQUAL;
        check(dev->CreateDepthStencilState(&dsTest,&visible));
        D3D11_BUFFER_DESC bd{};bd.BindFlags=D3D11_BIND_CONSTANT_BUFFER;
        bd.ByteWidth=sizeof(Views);bd.Usage=D3D11_USAGE_DEFAULT;
        check(dev->CreateBuffer(&bd,nullptr,&camera));
        // A fixed grid with explicit downsampling keeps fine edges repeatable
        // across overlapping surfaces, restarts and discontinuous seeks.
        supersample=make_unique<Target>((w*5+3)/4,(h*5+3)/4);
        D3D11_TEXTURE2D_DESC d{};
        d.Width=supersample->w;d.Height=supersample->h;
        d.ArraySize=d.MipLevels=d.SampleDesc.Count=1;
        d.BindFlags=D3D11_BIND_DEPTH_STENCIL;d.Format=DXGI_FORMAT_D24_UNORM_S8_UINT;
        check(dev->CreateTexture2D(&d,nullptr,&depth));
        check(dev->CreateDepthStencilView(depth.Get(),nullptr,&zbuf));
        d.Width=(w+2)/3;d.Height=(h+2)/3;d.SampleDesc.Count=1;
        reflection=make_unique<Target>(d.Width,d.Height,2);
        ComPtr<ID3D11Texture2D> mirrorDepth;
        check(dev->CreateTexture2D(&d,nullptr,&mirrorDepth));
        check(dev->CreateDepthStencilView(mirrorDepth.Get(),nullptr,&reflectionZ));
        d.Width=d.Height=extent;d.SampleDesc.Count=1;d.Format=DXGI_FORMAT_R16_TYPELESS;
        d.BindFlags|=D3D11_BIND_SHADER_RESOURCE;
        for(auto& s:shadows){
            check(dev->CreateTexture2D(&d,nullptr,&s.texture));
            D3D11_DEPTH_STENCIL_VIEW_DESC ds{};ds.Format=DXGI_FORMAT_D16_UNORM;ds.ViewDimension=D3D11_DSV_DIMENSION_TEXTURE2D;
            check(dev->CreateDepthStencilView(s.texture.Get(),&ds,&s.depth));
            D3D11_SHADER_RESOURCE_VIEW_DESC sv{};sv.Format=DXGI_FORMAT_R16_UNORM;sv.ViewDimension=D3D11_SRV_DIMENSION_TEXTURE2D;
            sv.Texture2D.MipLevels=1;check(dev->CreateShaderResourceView(s.texture.Get(),&sv,&s.read));
        }
    }
    void prepare(const Theme& t){
        for(auto& s:shadows)s.index=-1;
        for(auto& v:t.sequence)if(v.place>2){
            auto& asset=assets[v.place];if(asset.vb)continue;
            District d(v.place);
            asset.count=UINT(d.triangles.size());
            D3D11_BUFFER_DESC desc{};desc.ByteWidth=asset.count*sizeof(BlockVertex);
            desc.BindFlags=D3D11_BIND_VERTEX_BUFFER;desc.Usage=D3D11_USAGE_IMMUTABLE;
            D3D11_SUBRESOURCE_DATA init{d.triangles.data(),0,0};
            check(dev->CreateBuffer(&desc,&init,&asset.vb));
        }
    }
    void upload(const Views& view){
        ctx->UpdateSubresource(camera.Get(),0,nullptr,&view,0,0);
        ctx->VSSetConstantBuffers(2,1,camera.GetAddressOf());ctx->PSSetConstantBuffers(2,1,camera.GetAddressOf());
    }
    void draw(const Theme& t,int index,float seconds,ID3D11VertexShader* triangle){
        auto& v=t.sequence[index];
        float end=index+1<t.sequence.size()?t.sequence[index+1].at:t.duration();
        float u=clamp((seconds-v.at+.6f)/(end-v.at+1.2f),0.f,1.f);
        P3 p=point3(v.from)*(1-u)+point3(v.to)*u;
        P3 forward=unit(point3(v.look)-p);
        P3 side=unit(cross3(District::Y,forward));
        P3 up=cross3(forward,side);
        Views normal{p.vec(v.lens),side.vec(),up.vec(),forward.vec(),unit(point3(v.sun)).vec(),{float(v.place)}};
        normal.show[3]=float(supersample->w);
        upload(normal);
        ctx->RSSetState(raster.Get());
        auto& s=shadows[index%2];
        auto& asset=assets[v.place];
        UINT stride=sizeof(BlockVertex),offset=0;
        ctx->IASetVertexBuffers(0,1,asset.vb.GetAddressOf(),&stride,&offset);
        if(s.index!=index){
            viewport(extent,extent);
            ctx->OMSetRenderTargets(0,nullptr,s.depth.Get());
            ctx->ClearDepthStencilView(s.depth.Get(),D3D11_CLEAR_DEPTH,1.f,0);
            ctx->IASetInputLayout(layout.Get());
            ctx->VSSetShader(light.Get(),nullptr,0);ctx->PSSetShader(nullptr,nullptr,0);
            ctx->Draw(asset.count,0);s.index=index;
        }
        auto geometry=[&](ID3D11RenderTargetView* rt,ID3D11DepthStencilView* z){
            // Depth only, then fill exactly the visible samples, including
            // sky at cleared depth. Expensive shading never runs behind a wall.
            ctx->OMSetRenderTargets(0,nullptr,z);
            ctx->ClearDepthStencilView(z,D3D11_CLEAR_DEPTH,1.f,0);
            ctx->IASetInputLayout(layout.Get());ctx->VSSetShader(model.Get(),nullptr,0);
            ctx->PSSetShader(nullptr,nullptr,0);ctx->Draw(asset.count,0);
            ctx->OMSetDepthStencilState(visible.Get(),0);
            ctx->OMSetRenderTargets(1,&rt,z);
            ctx->VSSetShader(triangle,nullptr,0);ctx->IASetInputLayout(nullptr);
            D3D11_VIEWPORT skyVp{0,0,float(rt==supersample->rtv.Get()?supersample->w:reflection->w),
                                  float(rt==supersample->rtv.Get()?supersample->h:reflection->h),1,1};
            ctx->RSSetViewports(1,&skyVp);
            ctx->PSSetShader(sky.Get(),nullptr,0);ctx->Draw(3,0);
            skyVp.MinDepth=0;ctx->RSSetViewports(1,&skyVp);
            ctx->PSSetSamplers(1,1,pcf.GetAddressOf());
            ctx->PSSetShaderResources(12,1,s.read.GetAddressOf());
            ctx->IASetInputLayout(layout.Get());ctx->VSSetShader(model.Get(),nullptr,0);
            ctx->PSSetShader(material.Get(),nullptr,0);ctx->Draw(asset.count,0);
            ctx->OMSetDepthStencilState(nullptr,0);
            ctx->OMSetRenderTargets(0,nullptr,nullptr);
        };
        if(v.place>=5){
            const float water[]={-9.75f,-.01f,-12.84f,-11.f};
            float level=water[v.place-5];
            Views mirror=normal;
            mirror.eye[1]=2*level-mirror.eye[1];
            mirror.front[1]*=-1; mirror.up[1]*=-1;
            mirror.show[1]=1;mirror.show[2]=level;mirror.show[3]=float(reflection->w);
            upload(mirror);
            viewport(reflection->w,reflection->h);
            geometry(reflection->rtv.Get(),reflectionZ.Get());
            ctx->GenerateMips(reflection->srv.Get());
            ctx->PSSetShaderResources(13,1,reflection->srv.GetAddressOf());
            upload(normal);
        }
        viewport(supersample->w,supersample->h);
        geometry(supersample->rtv.Get(),zbuf.Get());
        ID3D11ShaderResourceView* empty[2]{};ctx->PSSetShaderResources(12,2,empty);
        ctx->RSSetState(nullptr);ctx->IASetInputLayout(nullptr);ctx->VSSetShader(triangle,nullptr,0);
    }
};
