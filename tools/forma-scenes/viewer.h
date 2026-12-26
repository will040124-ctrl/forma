#pragma once
#include <d2d1.h>
#include <dwrite.h>
#include <shellapi.h>
#include <chrono>
#include <cwchar>
#pragma comment(lib,"user32.lib")
#pragma comment(lib,"shell32.lib")
#pragma comment(lib,"d2d1.lib")
#pragma comment(lib,"dwrite.lib")
#include "lettering.h"
#include "growth.h"
#include "score_audio.h"
struct TypeLayer {
    Lettering lyric;
    ComPtr<ID2D1Factory> factory;
    ComPtr<ID2D1RenderTarget> canvas;
    ComPtr<ID2D1SolidColorBrush> brush;
    ComPtr<IDWriteFactory> fonts;
    ComPtr<IDWriteTextFormat> format;
    float w,h;
    TypeLayer(const Target& out):w(float(out.w)),h(float(out.h)){
        check(D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, factory.GetAddressOf()));
        ComPtr<IDXGISurface> surface; check(out.tex.As(&surface));
        auto p=D2D1::RenderTargetProperties(D2D1_RENDER_TARGET_TYPE_DEFAULT,
            D2D1::PixelFormat(DXGI_FORMAT_B8G8R8A8_UNORM,D2D1_ALPHA_MODE_PREMULTIPLIED),96,96);
        check(factory->CreateDxgiSurfaceRenderTarget(surface.Get(),&p,&canvas));
        canvas->SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        check(canvas->CreateSolidColorBrush(D2D1::ColorF(0xfff4dd),&brush));
        check(DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED,__uuidof(IDWriteFactory),reinterpret_cast<IUnknown**>(fonts.GetAddressOf())));
        check(fonts->CreateTextFormat(L"Microsoft YaHei UI",nullptr,DWRITE_FONT_WEIGHT_LIGHT,DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,h*.05f,L"zh-CN",&format));
        check(format->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER));
    }
    int index=-1;
    ComPtr<IDWriteTextLayout> layout;
    void paint(const Theme& theme,float t,bool guides,bool words) {
        canvas->BeginDraw();
        canvas->Clear(D2D1::ColorF(0,0.f));
        for(int i=0;i<int(theme.lyrics.size());i++){
            auto& l=theme.lyrics[i]; auto a=l.area;
            bool active=l.start<=t && t<l.end;
            float x=a[0]*w,y=a[1]*h,tw=a[2]*w,th=a[3]*h;
            if(guides){
                brush->SetColor(D2D1::ColorF(active?0xffd17a:0xffffff,active?.94f:.45f));
                canvas->DrawRectangle(D2D1::RectF(x,y,x+tw,y+th),brush.Get(),1.4f);
            }
            if(theme.relief){
                if(words&&l.start-.03f<t){
                    float release=l.end+3.1f;
                    for(size_t j=i+1;j<theme.lyrics.size();j++){
                        if(abs(theme.lyrics[j].area[1]-l.area[1])<.15f){
                            release=min(release,theme.lyrics[j].start-.035f);break;
                        }
                    }
                    if(i+1==theme.lyrics.size()) release=theme.duration()-.12f;
                    if(t<release)lyric.engrave(canvas.Get(),brush.Get(),l,i,t,w,h,release);
                }
                continue;
            }
            if(theme.doom){
                if(words&&l.start-.03f<=t&&t<l.end+.16f)
                    lyric.paint(fonts.Get(),canvas.Get(),brush.Get(),l,i,t,w,h);
                continue;
            }
            if(!active||!words) continue;
            if(index!=i){
                layout.Reset();
                check(fonts->CreateTextLayout(l.text.c_str(),UINT32(l.text.size()),format.Get(),tw,th,&layout));
                DWRITE_TEXT_METRICS metrics{};
                float px=h*.05f;
                DWRITE_TEXT_RANGE all{0,UINT32(l.text.size())};
                do {
                    check(layout->SetFontSize(px,all));
                    check(layout->GetMetrics(&metrics));
                    px*=.9f;
                } while((metrics.height>th || metrics.width>tw || (l.text.size()<11&&metrics.lineCount>1))&&px>=10);
                index=i;
            }
            float u=clamp((t-l.start)/.62f,0.f,1.f);
            float v=clamp((l.end-t)/.46f,0.f,1.f);
            float f=u*u*(3-2*u), alpha=f*v*v*(3-2*v);
            if(l.motion==L"rise") y+=(1-f)*.031f*h;
            if(l.motion==L"drift") x+=(1-f)*.028f*w;
            auto draw=[&](float dy,UINT32 rgb,float strength){
                brush->SetColor(D2D1::ColorF(rgb,alpha*strength));
                canvas->DrawTextLayout({x,y+dy},layout.Get(),brush.Get(),D2D1_DRAW_TEXT_OPTIONS_CLIP|D2D1_DRAW_TEXT_OPTIONS_NO_SNAP);
            };
            draw(.0025f*h,0x14171c,.61f);
            draw(0,0xfff3de,1);
        }
        if(guides) {
            brush->SetColor(D2D1::ColorF(0xffca78));
            canvas->FillRectangle({0,h-4.f,w*t/theme.duration(),h},brush.Get());
        }
        check(canvas->EndDraw());
    }
};
struct View {
    bool muted=false,paused=false,guides=false,words=true,reload=false,dirty=true,next=false;
    float delta=0,seek=-1;
    std::filesystem::path path;
};
inline LRESULT CALLBACK events(HWND win,UINT msg,WPARAM key,LPARAM arg) {
    if(msg==WM_CREATE) SetWindowLongPtrW(win,GWLP_USERDATA,LONG_PTR(reinterpret_cast<CREATESTRUCTW*>(arg)->lpCreateParams));
    auto* p=reinterpret_cast<View*>(GetWindowLongPtrW(win,GWLP_USERDATA));
    if(!p) return DefWindowProcW(win,msg,key,arg);
    if(msg==WM_DROPFILES){
        HDROP files=reinterpret_cast<HDROP>(key); wchar_t path[4096]{};
        if(DragQueryFileW(files,0,path,4096)>0){ p->path=path;p->reload=true; }
        DragFinish(files);return 0;
    }
    if(msg==WM_DESTROY){PostQuitMessage(0);return 0;}
    if(msg==WM_PAINT) p->dirty=true;
    if(msg==WM_LBUTTONDOWN|| (msg==WM_MOUSEMOVE&&(key&MK_LBUTTON))){
        RECT b{};GetClientRect(win,&b);
        if(msg==WM_LBUTTONDOWN) SetCapture(win);
        p->seek=clamp(float(short(LOWORD(arg)))/max(1L,b.right),0.f,1.f);
        return 0;
    }
    if(msg==WM_LBUTTONUP){ReleaseCapture();return 0;}
    if(msg==WM_KEYDOWN) {
        if((arg&(1u<<30))&&key!=VK_LEFT&&key!=VK_RIGHT)return 0;
        p->dirty=true;
        switch(key){
          case 'M':p->muted=!p->muted;break;
          case VK_ESCAPE:DestroyWindow(win);break;
          case VK_SPACE:p->paused=!p->paused;break;
          case VK_HOME:p->seek=0;break;
          case VK_RIGHT:p->delta+=(GetKeyState(VK_SHIFT)&0x8000)?1.f/60:1.f;break;
          case VK_LEFT:p->delta-=(GetKeyState(VK_SHIFT)&0x8000)?1.f/60:1.f;break;
          case VK_F5:case 'R':p->reload=true;break;
          case VK_TAB:p->next=true;break;
          case 'G':p->guides=!p->guides;break;
          case 'L':p->words=!p->words;break;
        }
        return 0;
    }
    return DefWindowProcW(win,msg,key,arg);
}
inline std::wstring problem() {
    try{throw;}
    catch(winrt::hresult_error const& e){return std::wstring(e.message());}
    catch(std::exception const& e){return std::wstring(winrt::to_hstring(e.what()));}
    catch(...){return L"Unknown error";}
}
template<class Draw,class Change>
int show(std::filesystem::path path,Theme& theme,const Target& out,TypeLayer& type,Draw render,Change changed,bool test) {
    View v; v.path=path;
    ScoreAudio audio;
    if(test&&theme.doom&&filesystem::exists(path.parent_path().parent_path()/L"audio/FaultLine.wav"))
        require(audio.load(),"Invalid bundled score");
    WNDCLASSW wc{};wc.lpfnWndProc=events;wc.hInstance=GetModuleHandleW(nullptr);
    wc.lpszClassName=L"FormaSceneDraft";wc.hCursor=LoadCursorW(nullptr,MAKEINTRESOURCEW(32512));
    require(RegisterClassW(&wc)!=0,"Cannot register viewer");
    auto scale=min(1.f,.91f*min(GetSystemMetrics(SM_CXSCREEN)/float(out.w), GetSystemMetrics(SM_CYSCREEN)/float(out.h)));
    DWORD style=WS_CAPTION|WS_SYSMENU|WS_MINIMIZEBOX;
    RECT b{0,0,LONG(scale*out.w),LONG(scale*out.h)};
    AdjustWindowRect(&b,style,FALSE);
    HWND win=CreateWindowExW(WS_EX_ACCEPTFILES,wc.lpszClassName,L"Forma Scene",style,CW_USEDEFAULT,CW_USEDEFAULT,
                              b.right-b.left,b.bottom-b.top,nullptr,nullptr,wc.hInstance,&v);
    require(win!=nullptr,"Cannot create viewer");
    ComPtr<IDXGIDevice> dx;ComPtr<IDXGIAdapter> gpu;ComPtr<IDXGIFactory> factory;
    check(dev.As(&dx));check(dx->GetAdapter(&gpu));check(gpu->GetParent(IID_PPV_ARGS(&factory)));
    DXGI_SWAP_CHAIN_DESC sc{};sc.BufferDesc.Format=DXGI_FORMAT_B8G8R8A8_UNORM;
    sc.BufferDesc.Width=out.w;sc.BufferDesc.Height=out.h;sc.SampleDesc.Count=1;
    sc.BufferUsage=DXGI_USAGE_RENDER_TARGET_OUTPUT;sc.BufferCount=2;sc.OutputWindow=win;sc.Windowed=TRUE;
    sc.SwapEffect=DXGI_SWAP_EFFECT_FLIP_DISCARD;
    ComPtr<IDXGISwapChain> swap;check(factory->CreateSwapChain(dev.Get(),&sc,&swap));
    factory->MakeWindowAssociation(win,DXGI_MWA_NO_ALT_ENTER);
    ComPtr<ID3D11Texture2D> back;check(swap->GetBuffer(0,IID_PPV_ARGS(&back)));
    if(!test) ShowWindow(win,SW_SHOW);
    using Clock=std::chrono::steady_clock;
    auto prev=Clock::now();double at=0;int last=-1,drawn=0;
    while(true) {
        MSG m{};
        while(PeekMessageW(&m,nullptr,0,0,PM_REMOVE)){
            if(m.message==WM_QUIT) return 0;
            TranslateMessage(&m);DispatchMessageW(&m);
        }
        auto now=Clock::now();double dt=std::chrono::duration<double>(now-prev).count();prev=now;
        if(IsIconic(win)){audio.stop();WaitMessage();prev=Clock::now();continue;}
        if(v.next) {
            v.next=false;
            wchar_t exe[4096]{};
            GetModuleFileNameW(nullptr,exe,4096);
            auto name=path.filename();
            auto pick=name==L"wall.json"?L"afterglow.json":name==L"afterglow.json"?L"tide.json":
                      name==L"tide.json"?L"starter.json":L"wall.json";
            v.path=std::filesystem::path(exe).parent_path()/L"themes"/pick;
            v.reload=true;
        }
        if(v.reload){
            audio.stop();
            try {
                Theme fresh=Theme::read(v.path);
                if(v.path!=path){at=0;v.delta=0;v.seek=0;v.paused=false;}
                theme=std::move(fresh);path=v.path;changed();
                type.index=-1;at=min(at,double(theme.duration()));v.dirty=true;
            } catch(...){
                if(test) throw;
                MessageBoxW(win,problem().c_str(),L"无法载入，已保留原主题",MB_ICONWARNING);
                v.path=path;prev=Clock::now();
            }
            v.reload=false;
        }
        bool reposition=v.seek>=0||v.delta!=0;
        if(reposition){
            at=clamp(v.seek>=0?double(v.seek*theme.duration()):at+v.delta,0.,double(theme.duration()));
            v.seek=-1;v.delta=0;v.dirty=true;
        } else if(!v.paused) {
            if(at>=theme.duration()) at=0.;
            at+=dt;
            if(at>=theme.duration()) { at=theme.duration();v.paused=true;v.dirty=true; }
        }
        if(!test)audio.update(theme.doom&&!v.paused&&!v.muted&&GetCapture()!=win,at,reposition);
        int frame=int(at*60+.0001);
        if(!v.dirty && frame==last) {
            MsgWaitForMultipleObjects(0,nullptr,FALSE,v.paused?INFINITE:2,QS_ALLINPUT);continue;
        }
        if((v.dirty||frame/60!=last/60) && !test){
            wchar_t title[320]{};
            swprintf_s(title,L"%ls    %u × %u    %.1f / %.1f s    %ls  %ls   ·   空格 播放/暂停   ·   拖动定位   ·   Tab 换主题   ·   G 构图   ·   L 文字   ·   F5 重载",
               theme.name.c_str(),out.w,out.h,at,theme.duration(),v.paused?L"已暂停":L"",theme.doom?(audio.unavailable?L"音频不可用":v.muted?L"M 开声音":L"M 静音"):L"");
            SetWindowTextW(win,title);
        }
        render(frame,v.guides,v.words);
        ctx->CopyResource(back.Get(),out.tex.Get());
        check(swap->Present(1,0)); v.dirty=false;last=frame;
        if(test){
            if(++drawn==1) { SendMessageW(win,WM_KEYDOWN,'M',0); SendMessageW(win,WM_KEYDOWN,'G',0); SendMessageW(win,WM_KEYDOWN,VK_SPACE,0); }
            if(drawn==2){SendMessageW(win,WM_KEYDOWN,VK_F5,0);SendMessageW(win,WM_KEYDOWN,VK_RIGHT,0);}
            if(drawn==3) {require(v.muted&&v.guides&&v.paused&&last>=60,"Viewer input failed");SendMessageW(win,WM_KEYDOWN,VK_TAB,0);}
            if(drawn==4) {require(!v.paused&&last==0,"Theme switching failed");DestroyWindow(win);}
        }
    }
}
