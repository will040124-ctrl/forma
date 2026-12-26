#pragma once
#include <random>

// A single transparent native-resolution sheet of procedural geometry. Each
// branch, pair of leaves and seed head is generated once. Motion uses absolute time.
struct Growth {
    ID2D1RenderTarget* pen;
    ID2D1SolidColorBrush* brush;
    ComPtr<ID2D1Factory> factory;
    std::mt19937 seed{74011};
    using P=D2D1_POINT_2F;
    float rng(){return float(seed()>>8)*(1.f/16777216);}
    static P add(P p,float x,float y){return {p.x+x,p.y+y};}
    void tint(float light,float gold=0){
        brush->SetColor(D2D1::ColorF(.025f+light*.29f+gold*.30f,.045f+light*.332f+gold*.113f,
            .050f+light*.128f+gold*.023f,1.f));
    }
    void stroke(P a,P b,float r){pen->DrawLine(a,b,brush,r);}
    void leaf(P p,float angle,float size,float back){
        float dx=size*sinf(angle),dy=size*cosf(angle);
        float width=.15f+.31f*rng(),lean=(rng()-.5f)*.41f;
        auto rel=[&](float a,float b){return add(p,dx*a-dy*b,dy*a+dx*b);};
        P tip=rel(1,lean*.8f);
        ComPtr<ID2D1PathGeometry> shape;check(factory->CreatePathGeometry(&shape));
        ComPtr<ID2D1GeometrySink> sink;check(shape->Open(&sink));
        sink->BeginFigure(p,D2D1_FIGURE_BEGIN_FILLED);
        sink->AddBezier({rel(-.075f,width*.87f),rel(.44f,width),tip});
        sink->AddBezier({rel(.62f,lean-width*.72f),rel(.05f,lean-width*1.12f),p});
        sink->EndFigure(D2D1_FIGURE_END_CLOSED);check(sink->Close());sink.Reset();
        float k=rng();
        tint(back*(.17f+.83f*k),back*k*k*.78f);
        pen->FillGeometry(shape.Get(),brush);
        tint(.08f+back*.23f);
        stroke(p,rel(.78f,lean*.4f),size*.031f);
        tint(back*1.14f,back*.65f);
        stroke(rel(.52f,lean*.21f+width*.59f),tip,.61f);
    }
    void vine(float x,float y,float reach,float width,float light,float bend){
        auto a=P{x,y};float phi=rng()*6.28f;
        float zig=.5f+rng();
        int count=int(reach/(10+width*.08f))+1;
        for(int i=1;i<=count;i++){
            float t=float(i)/count;
            auto b=P{x+bend*t+(.49f+t)*width*.47f*sinf(t*8*zig+phi)+rng()*5,y+t*reach};
            tint(.43f*light);stroke(a,b,lerp(2.9f,.54f,t));
            if(rng()>.155f) {
                int sign=i%2?1:-1;
                P end=add(a,sign*(4+8*rng()),rng()*11);
                stroke(a,end,1.1f);
                leaf(end,sign*(.58f+1.28f*rng()),width*(1.25f-.71f*t)*(.49f+.85f*rng()),light);
                if(rng()<.36f)leaf(end,-sign*.53f,width*.61f,light*.69f);
            }
            a=b;
        }
    }
    void tuft(float x,float y,float h,float illumination){
        float wind=rng()*.64f-.2f;
        for(int j=0;j<19;j++){
            float s=(rng()-.5f)*1.5f+wind;
            float height=(.25f+.75f*rng())*h;
            P start{x+rng()*19-9,y+rng()*6};
            float k=rng();tint(illumination*k,illumination*k*k*.78f);
            P p=start;
            for(int i=1;i<=6;i++){
                float v=i/6.f;
                P q=add(start,s*height*v*(v+.2f),-height*(v-.6f*abs(s)*v*v));
                stroke(p,q,lerp(2.8f,.52f,v));p=q;
            }
            if(k>.87f){
                tint(illumination,illumination*.85f);
                stroke(p,add(p,s*16,-8),1.9f);
            }
        }
    }
    // The wall sees only a filtered projection of the tree beyond the opening.
    void limb(P a,float angle,float length,float radius,int order){
        float curve=(rng()-.5f)*.72f;
        for(int i=0;i<9;i++){
            float u=(i+1)/9.f;
            angle+=curve/9+(rng()-.5f)*.23f;
            float dist=length*(.077f+.062f*rng());
            P b=add(a,sinf(angle)*dist,cosf(angle)*dist);
            float r=radius*(1-.68f*u);
            stroke(a,b,max(.8f,r));
            if(order && i>=1 && (i&1)){
                float side=((i==3||i==7)?1.f:-1.f);
                limb(b,angle+side*(.39f+.83f*rng()),length*(.28f+.33f*rng()),max(1.f,r*.58f),order-1);
            }
            if(!order && i>0 && rng()>.23f){
                float s=(i&1)?1.f:-1.f;
                float theta=angle+s*(.39f+rng()*1.38f);
                leaf(b,theta,12+32*rng(),.3f);
                if(rng()>.51f)leaf(b,angle-s*.74f,9+29*rng(),.2f);
            }
            a=b;
        }
    }
    Growth(ID2D1RenderTarget* p,ID2D1SolidColorBrush* ink,float w,float h,bool shadow=false):pen(p),brush(ink){
        using namespace D2D1;
        pen->GetFactory(&factory);
        pen->BeginDraw();pen->Clear(ColorF(0,0.f));
        pen->SetTransform(Matrix3x2F::Scale(w/1920,h/1080));
        if(shadow){
            tint(.25f);
            limb({1980,932},-2.28f,1020,48,4);
            limb({2020,641},-1.69f,542,23,3);
            limb({1560,-58},-1.21f,688,21,3);
            limb({-35,-42},1.27f,643,28,3);
            limb({-42,126},.84f,363,9,3);
            limb({-40,1030},2.27f,471,16,3);
            pen->SetTransform(Matrix3x2F::Identity());
            check(pen->EndDraw());
            return;
        }
        for(int j=0;j<43;j++){
            float x=1260+700*rng();
            float reach=(.34f+.76f*rng())*(.26f+clamp((x-1250)/670,0.f,1.f))*330;
            vine(x,-38,reach,17+17*rng(),.45f+.45f*rng(),rng()*82-72);
        }
        vine(1581,-24,451,31,.85f,-135);
        vine(1831,-34,571,29,.76f,-99);
        vine(1511,-46,263,23,.95f,-86);
        for(int j=0;j<18;j++)vine(rng()*333,-55,68+rng()*121,20+17*rng(),.24f,rng()*85);
        for(int i=0;i<89;i++){
            float x=rng();float slope=1-x;
            float bx=x*680;
            float by=1096+24*x;
            tuft(bx,by,35+(76+rng()*204)*slope*slope,.19f+.64f*rng());
            tuft(1920-x*433,1096+x*19,(90+207*rng())*slope+15.f,.28f+.53f*rng());
        }
        for(int i=0;i<184;i++){
            float x=rng(),r=19+rng()*61;
            float bx=i%2?x*378:1920-x*321;
            P root{bx,1103-rng()*(73-55*x)};
            tint(.12f);stroke(root,add(root,-8,73),1.6f);
            leaf(root,2.44f+rng()*1.6f,r*(1-.53f*x),.06f+.50f*rng());
        }
        pen->SetTransform(Matrix3x2F::Identity());
        check(pen->EndDraw());
    }
};
