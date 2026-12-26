// An inscription is placed as a unit. Its internal joints follow the voice,
// while the base line and tracking belong to the architecture of each shot.
#pragma once
#include <string_view>
struct Inscription {
    int first, count;
    float left, top, size, span;
    bool vertical=false;
};
struct Mark { float x,y,em; int group; bool vertical; };
// Coordinates on the 16:9 design film, with a shared cap height for each group.
inline Mark markFor(int line,int j){
    static constexpr Inscription plates[10][2]={
        {{0,2,.114f,.314f,.098f,.106f},{2,4,.134f,.44f,.158f,.34f}},
        {{0,2,.060f,.229f,.100f,.10f},{2,5,.067f,.360f,.114f,.284f}},
        {{0,3,.113f,.202f,.100f,.16f},{3,2,.282f,.149f,.164f,.164f}},
        {{0,2,.062f,.200f,.089f,.20f,true},{2,2,.121f,.211f,.202f,.207f}},
        {{0,2,.338f,.141f,.133f,.15f},{2,2,.492f,.11f,.159f,.176f}},
        {{0,2,.079f,.175f,.111f,.124f},{2,4,.122f,.305f,.132f,.308f}},
        {{0,4,.115f,.187f,.096f,.205f},{4,2,.323f,.137f,.15f,.157f}},
        {{0,1,.312f,.131f,.144f,.083f},{1,2,.394f,.123f,.142f,.165f}},
        {{0,2,.080f,.20f,.077f,.169f,true},{2,2,.131f,.229f,.186f,.401f,true}},
        {{0,2,.125f,.322f,.099f,.109f},{2,2,.171f,.428f,.211f,.236f}}
    };
    int g=j>=plates[line][1].first;
    auto& p=plates[line][g];
    float t=(j-p.first+.5f)/p.count;
    return {p.left+(p.vertical?.225f*p.size:p.span*t),p.top+(p.vertical?p.span*t:p.size*.5f),p.size,g,p.vertical};
}

#include "traces.h"
struct Lettering {
    using P=D2D1_POINT_2F;
    struct Stroke {vector<P> nodes; vector<float> dist;float total=0;};
    struct Writing {vector<Stroke> lines;float length=0;ComPtr<ID2D1PathGeometry> settled;};
    map<wchar_t,Writing> cache;
    map<wstring,ComPtr<ID2D1PathGeometry>,less<>> outlines;
    static float smooth(float a,float b,float x){
        float v=clamp((x-a)/(b-a),0.f,1.f);return v*v*(3-2*v);
    }
    static float length(P a,P b){return hypotf(a.x-b.x,a.y-b.y);}
    static P mix(P a,P b,float f){return {lerp(a.x,b.x,f),lerp(a.y,b.y,f)};}
    static Writing parse(wchar_t code){
        auto ptr=traceOf(code);
        require(ptr!=nullptr,"Missing DOOM hand lettering");
        Writing g;
        while(*ptr){
            vector<P> points;
            while(*ptr && *ptr!=L' '){
                for(int i=0;i<4;i++) require(ptr[i]>=L'0'&&ptr[i]<=L'9',"Broken control point");
                auto n=[](wchar_t const* c){return float((c[0]-48)*10+c[1]-48);};
                points.push_back({n(ptr),n(ptr+2)});ptr+=4;
            }
            if(*ptr)++ptr;
            Stroke s;
            auto add=[&](P p){
                if(!s.nodes.empty()){
                    float d=length(p,s.nodes.back());
                    if(d<.01f)return;
                    s.total+=d;
                }
                s.nodes.push_back(p);s.dist.push_back(s.total);
            };
            add(points.front());
            for(size_t i=1;i<points.size();++i){
                auto a=points[i-1],b=points[i];
                auto p0=i>1?points[i-2]:a,p3=i+1<points.size()?points[i+1]:b;
                int count=max(4,int(length(a,b)/2.f));
                for(int k=1;k<=count;k++){
                    float u=float(k)/count;
                    auto curve=[&](float w,float x,float y,float z){
                        return lerp(x,y,u*u*(3-2*u))+.33f*u*(1-u)*((1-u)*(y-w)-u*(z-x));
                    };
                    add({curve(p0.x,a.x,b.x,p3.x),curve(p0.y,a.y,b.y,p3.y)});
                }
            }
            require(s.total>0,"Empty DOOM stroke");
            g.length+=s.total+6; g.lines.push_back(std::move(s));
        }
        return g;
    }
    // A broad, chipped paint marker. Change pressure across the stroke, drag a
    // second narrow edge alongside long strokes. The centre line never changes with frame rate.
    ComPtr<ID2D1PathGeometry> form(ID2D1RenderTarget* canvas,Writing& g,float fraction){
        if(fraction>=1&&g.settled)return g.settled;
        ComPtr<ID2D1Factory> factory; canvas->GetFactory(&factory);
        ComPtr<ID2D1PathGeometry> shape;check(factory->CreatePathGeometry(&shape));
        ComPtr<ID2D1GeometrySink> sink;check(shape->Open(&sink));
        sink->SetFillMode(D2D1_FILL_MODE_WINDING);
        float limit=g.length*fraction;
        int id=0;
        float width=clamp(2.84f-.077f*g.lines.size(),1.64f,2.65f);
        for(auto& s:g.lines){
            if(limit<.12f)break;
            vector<P> lo,hi,lip,edge;
            float seed=5.17f*++id;
            for(size_t k=0;k<s.nodes.size();k++){
                auto p=s.nodes[k];
                auto a=s.nodes[k?k-1:0],b=s.nodes[min(k+1,s.nodes.size()-1)];
                if(s.dist[k]>limit&&k>0)p=mix(a,p,(limit-s.dist[k-1])/(s.dist[k]-s.dist[k-1]));
                float d=max(.01f,length(a,b));
                P n{(b.y-a.y)/d,(a.x-b.x)/d};
                float v=min(limit,s.dist[k]),u=v/s.total;
                float pressure=.88f+.135f*sinf(seed+.109f*v)+.075f*sinf(.47f*v)+.12f*abs(n.x);
                pressure*=lerp(.56f,1.f,smooth(0,6,v))*lerp(.12f,1.f,smooth(0,min(13.f,s.total*.52f),s.total-v));
                float r=width*pressure;
                float jitter=.27f*sinf(seed+v*.43f)+.17f*cosf(v*1.45f);
                auto point=[&](float m)->P{return {p.x+n.x*(m+jitter),p.y+n.y*(m+jitter)};};
                lo.push_back(point(-r));
                hi.push_back(point(r));
                if(s.total>28&&u>.12f&&u<.92f){
                    lip.push_back(point(r+.55f));edge.push_back(point(r+1.f+.24f*sinf(seed+v*.22f)));
                }
                if(s.dist[k]>=limit)break;
            }
            auto path=[&](vector<P>& l,vector<P>& r){
                if(l.size()<2)return;
                sink->BeginFigure(l[0],D2D1_FIGURE_BEGIN_FILLED);
                sink->AddLines(l.data()+1,UINT32(l.size()-1));
                reverse(r.begin(),r.end());
                sink->AddLines(r.data(),UINT32(r.size()));sink->EndFigure(D2D1_FIGURE_END_CLOSED);
            };
            path(lo,hi);path(lip,edge);limit-=s.total+6;
        }
        check(sink->Close());sink.Reset();
        if(fraction>=1)g.settled=shape;
        return shape;
    }
    void stamp(ID2D1RenderTarget* canvas,ID2D1SolidColorBrush* brush,wchar_t code,
               float x,float y,float em,float f,float alpha,float angle){
        using namespace D2D1;
        if(f<=0||alpha<=0)return;
        auto& g=cache[code];if(g.lines.empty())g=parse(code);
        auto shape=form(canvas,g,f);
        auto basis=Matrix3x2F::Translation(-50,-50)*Matrix3x2F::Skew(-6,0)*Matrix3x2F::Scale(em*.0092f,em*.01f)
                  *Matrix3x2F::Rotation(angle)*Matrix3x2F::Translation(x,y);
        canvas->SetTransform(basis);
        brush->SetColor(ColorF(0xfaf1d9,alpha));canvas->FillGeometry(shape.Get(),brush);
        canvas->SetTransform(Matrix3x2F::Identity());
    }
    // The host supplies the same grapheme and word ranges as the glass pass.
    // The standalone preview has fixed authored lines and can omit this array.
    struct PenMark {
        uint32_t offset,units,roman;
        float left,width,duration,pressure;
    };
    static_assert(sizeof(PenMark)==28);
    // Offsets stay in UTF-16 for the source timings. Only visible characters
    // consume pen time. Cache the two courses independently through a handoff.
    struct Cell {
        size_t offset;
        UINT units;
        float left;
        ComPtr<IDWriteTextLayout> substitute;
        float width=1;
        bool roman=false;
        float right()const{return left+width;}
    };
    struct Course {
        wstring text;
        vector<Cell> cells;
        size_t split=0;
        void compose(const wstring& source,const PenMark* marks=nullptr,UINT count=0,UINT wrapAt=0){
            // The same text can switch between whole words, graphemes and
            // handwritten letters while paused. Never reuse a different plan.
            if(text==source){
                if(!marks)return;
                bool same=cells.size()==count && split==(wrapAt<count?wrapAt:0);
                for(UINT i=0;same&&i<count;++i){
                    const auto& c=cells[i];const auto& m=marks[i];
                    same=c.offset==m.offset&&c.units==m.units&&c.roman==(m.roman!=0)
                        &&c.left==m.left&&c.width==m.width;
                }
                if(same)return;
            }
            text=source;cells.clear();split=0;
            if(marks){
                for(UINT j=0;j<count;++j){
                    const auto& m=marks[j];
                    require(size_t(m.offset)+m.units<=text.size()&&m.units&&m.width>0,"Invalid lyric range");
                    cells.push_back({m.offset,m.units,m.left,{},m.width,m.roman!=0});
                }
                if(wrapAt<count)split=wrapAt;
                return;
            }
            float left=0,gap=0;
            for(size_t j=0;j<text.size();){
                wchar_t c=text[j];
                if(c==L' '||c==0x3000||c==0x200b){
                    if(!cells.empty())gap=min(1.f,gap+(c==0x3000?1.f:c==L' '?.46f:0.f));
                    ++j;continue;
                }
                // A supplementary ideograph is a single cell and a single cut.
                UINT units=(c>=0xd800&&c<=0xdbff&&j+1<text.size())?2:1;
                left+=gap;gap=0;
                cells.push_back({j,units,left,{}});
                ++left;j+=units;
            }
            // Pick a balanced break, preferring an existing pause near the middle.
            float best=left*3+10;
            for(size_t j=1;j<cells.size();++j){
                float end=cells[j-1].left+1,begin=cells[j].left;
                wchar_t prev=text[cells[j-1].offset],next=text[cells[j].offset];
                float score=abs(end-(left-begin));
                // Allow a couple of cells of imbalance to keep a phrase together.
                if(begin>end||wstring_view(L"，。！？、：；,!?;").find(prev)!=wstring_view::npos)
                    score-=4.f;
                if(wstring_view(L"，。！？、：；,!?;）】》」”’").find(next)!=wstring_view::npos||
                   wstring_view(L"（【《「“‘").find(prev)!=wstring_view::npos)
                    score+=left;
                if(score<best){best=score;split=j;}
            }
        }
    };
    array<Course,5> courses;
    ComPtr<IDWriteTextFormat> substituteFont,romanFont;
    // Industrial lettering stays a single shaped unit, including accents and
    // apostrophes. Fit once to the reserved measure, never as a word appears.
    void latin(IDWriteFactory* fonts,ID2D1RenderTarget* canvas,ID2D1SolidColorBrush* brush,
               Cell& cell,const wchar_t* word,float progress,UINT visible,ID2D1SolidColorBrush* hidden){
        if(!romanFont){
            check(fonts->CreateTextFormat(L"Bahnschrift",nullptr,DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,DWRITE_FONT_STRETCH_SEMI_CONDENSED,92,L"en-US",&romanFont));
            check(romanFont->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER));
            check(romanFont->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER));
            check(romanFont->SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP));
        }
        float width=cell.width*96;
        if(!cell.substitute){
            check(fonts->CreateTextLayout(word,cell.units,romanFont.Get(),width,100,&cell.substitute));
            DWRITE_TEXT_METRICS m{};
            check(cell.substitute->GetMetrics(&m));
            if(m.width>width)
                check(cell.substitute->SetFontSize(92*width/m.width,{0,cell.units}));
        }
        // The target owns the transparent brush. Drop the effect immediately
        // so a layout can survive a resize without retaining a retired surface.
        const DWRITE_TEXT_RANGE tail{visible,cell.units-visible};
        if(tail.length&&hidden)check(cell.substitute->SetDrawingEffect(hidden,tail));
        brush->SetOpacity(.48f+.52f*smooth(0,1,progress));
        canvas->DrawTextLayout({50-width*.5f,-2},cell.substitute.Get(),brush,D2D1_DRAW_TEXT_OPTIONS_NO_SNAP);
        brush->SetOpacity(1);
        if(tail.length&&hidden)check(cell.substitute->SetDrawingEffect(nullptr,tail));
    }
    void substitute(IDWriteFactory* fonts,ID2D1RenderTarget* canvas,ID2D1SolidColorBrush* brush,
                    Cell& cell,const wchar_t* text,float progress){
        if(!fonts)return;
        if(!substituteFont){
            check(fonts->CreateTextFormat(L"Microsoft YaHei UI",nullptr,DWRITE_FONT_WEIGHT_LIGHT,
                DWRITE_FONT_STYLE_NORMAL,DWRITE_FONT_STRETCH_NORMAL,86,L"zh-CN",&substituteFont));
            check(substituteFont->SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER));
            check(substituteFont->SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER));
            check(substituteFont->SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP));
        }
        if(!cell.substitute)
            check(fonts->CreateTextLayout(text,cell.units,substituteFont.Get(),100,100,&cell.substitute));
        // Preserve the original glyph, with the same wall transform and depth.
        // Do not synthesize a stroke order for a character we don't know.
        brush->SetOpacity(smooth(0,.74f,progress));
        canvas->DrawTextLayout({0,-4},cell.substitute.Get(),brush,D2D1_DRAW_TEXT_OPTIONS_NO_SNAP);
        brush->SetOpacity(1);
    }

    // A wall inscription stores depth and pigment separately, never a display colour.
    // Faded lines remain cut into the wall until the next phrase needs the space.
    void engrave(ID2D1RenderTarget* canvas,ID2D1SolidColorBrush* brush,
                 const Lyric& line,int i,float t,float w,float h,float release,IDWriteFactory* fonts=nullptr,
                 const PenMark* marks=nullptr,UINT count=0,UINT splitAt=0,UINT voice=0,bool stamped=false,
                 ID2D1SolidColorBrush* hidden=nullptr,float accent=1.f){
        using namespace D2D1;
        int variant=i==8?3:i==9?4:i;
        auto& a=line.area;
        auto& course=courses[voice?1+voice:i%2];
        course.compose(line.text,marks,count,splitAt);
        auto& cells=course.cells;
        if(cells.empty())return;
        float span=cells.back().right();
        size_t split=course.split;
        bool wrap=split>0&&span>max(10.f,(voice?13.f:9.f)*w/h);
        float measure=wrap?max(cells[split-1].right(),span-cells[split].left):span;
        float advance=a[2]*w/measure;
        if(voice)advance=min(advance,1.12f*a[3]*h);
        float em=min(a[3]*h*(wrap?.46f:1.f),advance*1.06f);
        float depth=1-.625f*smooth(line.end-.08f,line.end+.68f,t);
        float fade=1-smooth(release-(voice?.48f:.83f),release,t);
        float bright=(1-smooth(line.end-.13f,line.end+.55f,t))*(voice?.76f:.93f);
        if(fade<=0)return;
        for(size_t j=0;j<cells.size();j++){
            auto& cell=cells[j];
            float onset=line.stamps[cell.offset];
            float duration=j+1==cells.size()?.244f:
                clamp((line.stamps[cells[j+1].offset]-onset)*.81f,.055f,.53f);
            if(marks)duration=marks[j].duration;
            float f=clamp((t-onset+(marks?0.f:.023f))/duration,0.f,1.f);
            if(f<=0)continue;
            bool lower=wrap&&j>=split;
            float start=lower?cells[split].left:0.f;
            float end=wrap&&!lower?cells[split-1].right():span;
            float dx=cell.left+(cell.width-1)*.5f-(start+end)*.5f;
            float seed=j*5.61f+variant*17.23f;
            float size=em*(1+.05f*sinf(seed)+.088f*float(j+1==cells.size()));
            float x=(a[0]+a[2]*.5f)*w+advance*(dx+.5f);
            float y=(a[1]+a[3]*(wrap?(lower?.76f:.24f):.5f))*h+
                    em*(.042f*cosf(seed)-(wrap?.009f:.042f)*dx);
            if(cell.roman)size=em*.99f;
            auto basis=Matrix3x2F::Translation(-50,-50)*Matrix3x2F::Skew(cell.roman?0.f:-4.f,0)*
                       Matrix3x2F::Scale(size*.00976f,size*.01f)*
                       Matrix3x2F::Rotation(cell.roman?(wrap?-.55f:-2.15f):-2.2f+3.4f*sinf(seed))*Matrix3x2F::Translation(x,y);
            canvas->SetTransform(basis);
            // Drive cut depth, displaced powder and the width of the nib
            // together. Keep the settled geometry cache independent of timing.
            float pressure=clamp(accent*(marks?marks[j].pressure:1.f),.82f,1.22f);
            float density=pressure*lerp(.9f,1.f,smooth(0.f,.28f,f));
            brush->SetColor(D2D1::ColorF(min(1.f,depth*(.46f+.54f*density)),min(1.f,bright*density),.0f,fade));
            wchar_t c=line.text[cell.offset];
            if(cell.roman){
                auto first=line.stamps.begin()+cell.offset;
                UINT visible=UINT(upper_bound(first,first+cell.units,t)-first);
                latin(fonts,canvas,brush,cell,line.text.data()+cell.offset,f,visible,hidden);
            }else if(cell.units==1&&(cache.contains(c)||traceOf(c))){
                auto& g=cache[c];if(g.lines.empty())g=parse(c);
                float travel=lerp(f,smooth(0.f,1.f,f),.36f);
                auto shape=form(canvas,g,stamped?1.f:travel);
                if(stamped)brush->SetOpacity(smooth(0.f,1.f,f));
                canvas->FillGeometry(shape.Get(),brush);
                // Stamps use the same nib width as completed pen strokes.
                if(pressure>1.018f)
                    canvas->DrawGeometry(shape.Get(),brush,(pressure-1.f)*3.25f);
                if(stamped)brush->SetOpacity(1);
            }else if(auto outline=outlines.find(wstring_view(line.text.data()+cell.offset,cell.units));
                     outline!=outlines.end()){
                // The outline has no stroke-order information. Reveal the
                // whole cut under pressure while retaining all its counters.
                brush->SetOpacity(smooth(0.f,.92f,f));
                canvas->FillGeometry(outline->second.Get(),brush);
                brush->SetOpacity(1);
            }else{
                substitute(fonts,canvas,brush,cell,line.text.data()+cell.offset,f);
            }
            canvas->SetTransform(Matrix3x2F::Identity());
        }
    }
    void paint(IDWriteFactory*,ID2D1RenderTarget* canvas,ID2D1SolidColorBrush* brush,
               const Lyric& line,int i,float time,float w,float h){
        float fit=min(h,w*.5625f);
        for(int j=0;j<int(line.text.size());j++) {
            Mark m=markFor(i,j);
            float age=time-line.stamps[j];
            if(age<-.082f) continue;
            float gap=(j+1<line.stamps.size()?line.stamps[j+1]:line.end)-line.stamps[j];
            float duration=clamp(gap*.78f,.19f,.54f);
            // Preserve a full, readable hold on the last ideograph of each phrase.
            if(j+1==line.stamps.size())duration=min(duration,.256f);
            float f=clamp((age+.03f)/duration,0.f,1.f);
            float seed=j*4.13f+i*17.8f;
            float em=fit*m.em*(1+.058f*cosf(seed));
            float slope=m.vertical?0:(m.x-markFor(i,0).x)*.133f;
            float x=m.x*w+em*.024f*sinf(seed);
            float y=m.y*h+em*.057f*sinf(seed+.96f)-fit*slope;
            float exit=smooth(line.end+.1f,line.end+.16f,time);
            float angle=-3+3.5f*sinf(seed+8.7f);
            stamp(canvas,brush,line.text[j],x,y,em,f,1-exit,angle);
        }
    }
};
