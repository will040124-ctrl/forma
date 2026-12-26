#pragma once
#include "traces.h"
#include <algorithm>
#include <array>
#include <cmath>
#include <fstream>
#include <string>
#include <vector>
#include <winrt/Windows.Foundation.Collections.h>
#include <winrt/Windows.Data.Json.h>
#include <filesystem>
#include <map>
#pragma comment(lib,"windowsapp.lib")
using winrt::Windows::Data::Json::JsonObject;
using V4=std::array<float,4>;
struct Box { V4 low,high; };
struct Shot { float at; V4 eye,lighting; bool linear; };
struct Lyric {
    float start,end;
    V4 area;
    std::wstring text,motion;
    std::vector<float> stamps;
};
struct Uniforms { V4 viewport, eye, sun, grade, weather, flags, inscription; };

inline void require(bool condition,const char* message) {
    if(!condition) throw std::runtime_error(message);
}
inline float valid(double v,double lo=-256.,double hi=256.){
    require(std::isfinite(v)&&v>=lo&&v<=hi,"Number out of range");
    return static_cast<float>(v);
}
inline V4 vectorOf(JsonObject const& o,const wchar_t* key, unsigned count,float lo=-256,float hi=256) {
    auto array=o.GetNamedArray(key); V4 result{};
    require(array.Size()==count,"Wrong vector length");
    for(unsigned i=0;i<count;++i) result[i]=valid(array.GetNumberAt(i),lo,hi);
    return result;
}
inline std::wstring choice(JsonObject const& o,const wchar_t* field,std::initializer_list<const wchar_t*> values) {
    auto s=o.GetNamedString(field);
    for(auto v:values) if(s==v) return std::wstring(s);
    throw std::runtime_error("Unknown choice in "+winrt::to_string(field));
}
inline void only(JsonObject const& o, std::initializer_list<const wchar_t*> keys){
    for(auto const& pair:o) {
        auto k=pair.Key();
        if(std::none_of(keys.begin(),keys.end(),[&](auto name){return k==name;}))
            throw std::runtime_error("Unknown field: "+winrt::to_string(k));
    }
}
struct Vista {
    float at,lens;
    int place;
    V4 from,to,look,sun;
};
struct Theme {
    std::wstring name;
    bool doom=false,relief=false;
    std::array<Box,64> solids{};
    std::vector<Shot> keys;
    std::vector<Vista> sequence;
    std::vector<Lyric> lyrics;
    V4 grade{}, weather{}, flags{}, projections{};
    float extinction=0;
    float duration() const { return keys.back().at; }
    static Theme read(const std::filesystem::path& p) {
        require(p.extension()==L".json" && std::filesystem::is_regular_file(p) && std::filesystem::file_size(p)<=256*1024,
                "Expected an existing .json file up to 256 KiB");
        std::ifstream input(p,std::ios::binary);
        std::string s((std::istreambuf_iterator<char>(input)),{});
        return parse_json(std::move(s));
    }
    static Theme parse_json(std::string s) {
        if(s.starts_with("\xef\xbb\xbf")) s.erase(0,3);
        Theme t;
        auto o=JsonObject::Parse(winrt::to_hstring(s));
        only(o,{L"projections",L"sequence",L"performance",L"$schema",L"seed",L"name",L"version",L"horizon",L"floor",L"rig",L"tint",L"cloud",L"wind",L"wet",L"keys",L"blocks",L"lyrics"});
        require(o.GetNamedNumber(L"version")==1,"Unsupported theme version");
        if(o.HasKey(L"performance")){
            auto mode=choice(o,L"performance",{L"doom",L"standard",L"relief"});
            t.relief=mode==L"relief";
            t.doom=t.relief||mode==L"doom";
        }
        if(o.HasKey(L"projections")){
            require(t.relief,"Projections require relief");
            auto light=o.GetNamedObject(L"projections");
            only(light,{L"clock",L"flock",L"train",L"eclipse",L"extinction"});
            auto amount=[&](const wchar_t* key){
                return light.HasKey(key)?valid(light.GetNamedNumber(key),0,1):0.f;
            };
            t.extinction=amount(L"extinction");
            t.projections={amount(L"clock"),amount(L"flock"),amount(L"train"),amount(L"eclipse")};
        }
        t.name=std::wstring(o.GetNamedString(L"name"));
        require(!t.name.empty()&&t.name.size()<=60,"Invalid name");
        if(o.HasKey(L"$schema")) require(o.GetNamedString(L"$schema")==L"../theme.schema.json", "Use the bundled schema reference");
        auto blocks=o.GetNamedArray(L"blocks");
        require(blocks.Size()<=64,"At most 64 blocks");
        t.flags={float(blocks.Size()),float(choice(o,L"horizon",{L"mountains",L"city"})==L"mountains"),
            float(choice(o,L"floor",{L"stone",L"ocean"})==L"ocean"),float(choice(o,L"rig",{L"none",L"gate"})==L"gate")};
        t.grade=vectorOf(o,L"tint",3,0,4);
        t.weather={valid(o.GetNamedNumber(L"cloud"),0,1),valid(o.GetNamedNumber(L"wind"),0,4),
            valid(o.GetNamedNumber(L"wet"),0,1),o.HasKey(L"seed")?valid(o.GetNamedNumber(L"seed"),0,100):0.f};
        const std::map<std::wstring,float> ids={{L"slab",1.f},{L"metal",2.f},{L"concrete",3.f},{L"rail",4.f},{L"basalt",5.f},{L"lamp",6.f}};
        for(unsigned i=0;i<blocks.Size();i++){
            auto obj=blocks.GetObjectAt(i);
            only(obj,{L"min",L"max",L"material",L"lift"});
            auto& b=t.solids[i]; b.low=vectorOf(obj,L"min",3); b.high=vectorOf(obj,L"max",3);
            for(int d=0;d<3;d++) require(b.low[d]<b.high[d],"Each block needs min < max on all axes");
            auto mat=ids.find(std::wstring(obj.GetNamedString(L"material")));
            require(mat!=ids.end(),"Unknown material");
            b.low[3]=mat->second;
            b.high[3]=obj.HasKey(L"lift")&&obj.GetNamedBoolean(L"lift")?1.f:0.f;
        }
        auto keys=o.GetNamedArray(L"keys");
        require(keys.Size()>=2&&keys.Size()<=256,"Expected 2 to 256 camera keys");
        for(auto const& item:keys){
            auto k=item.GetObject();
            only(k,{L"at",L"eye",L"lens",L"sun",L"lift",L"exposure",L"ease"});
            Shot shot{valid(k.GetNamedNumber(L"at"),0,900),vectorOf(k,L"eye",3),vectorOf(k,L"sun",2,-1,1),false};
            require(t.keys.empty()?shot.at==0:shot.at>=t.duration()+.05f,"First key at 0, then increasing by at least 0.05s");
            require(shot.eye[1]>.05f,"Camera must be above ground");
            shot.eye[3]=valid(k.GetNamedNumber(L"lens"),.45,2.5);
            shot.lighting[2]=valid(k.GetNamedNumber(L"lift"),-60,60);
            shot.lighting[3]=valid(k.GetNamedNumber(L"exposure"),.03,4);
            shot.linear=k.HasKey(L"ease")&&choice(k,L"ease",{L"smooth",L"linear"})==L"linear";
            t.keys.push_back(shot);
        }
        if(t.doom) require(t.duration()==40.f&&t.flags[3]==1.f,"DOOM requires a 40 second gate performance");
        if(o.HasKey(L"sequence")){
            require(!t.relief,"Relief uses one fixed wall");
            auto list=o.GetNamedArray(L"sequence");
            require(list.Size()>0&&list.Size()<=128,"Use one to 128 views");
            const std::map<std::wstring,int> scenes={{L"station",1},{L"gate",2},{L"habitat",3},
                {L"oculus",4},{L"viaduct",5},{L"cistern",6},{L"relay",7},{L"spillway",8}};
            for(auto const& item:list){
                auto v=item.GetObject();
                only(v,{L"at",L"place",L"from",L"to",L"look",L"lens",L"sun"});
                auto id=scenes.find(std::wstring(v.GetNamedString(L"place")));
                require(id!=scenes.end(),"Unknown architectural set");
                Vista s{};
                s.at=valid(v.GetNamedNumber(L"at"),0,t.duration());
                require(t.sequence.empty()?s.at==0:s.at>=t.sequence.back().at+1.2f,"First shot starts at zero, shots need 1.2s");
                s.place=id->second;
                if(s.place>2){
                    s.from=vectorOf(v,L"from",3);s.to=vectorOf(v,L"to",3);
                    s.look=vectorOf(v,L"look",3);s.sun=vectorOf(v,L"sun",3,-3,3);
                    s.lens=valid(v.GetNamedNumber(L"lens"),.35,1.95);
                    require(s.sun[1]>.01&&s.sun[2]>.01,"Light needs positive height and depth");
                    require(s.look[2]>std::max(s.from[2],s.to[2])+.2f,"Keep the camera behind its subject");
                }
                t.sequence.push_back(s);
            }
            require(t.duration()-t.sequence.back().at>=1.2f,"Last shot is too short");
        }
        auto lines=o.GetNamedArray(L"lyrics");
        require(lines.Size()<=512,"At most 512 cues");
        for(auto const& item:lines){
            auto l=item.GetObject();
            only(l,{L"stamps",L"at",L"end",L"area",L"text",L"motion"});
            Lyric row{valid(l.GetNamedNumber(L"at"),0,t.duration()),valid(l.GetNamedNumber(L"end"),0,t.duration()),
                vectorOf(l,L"area",4,0,1),std::wstring(l.GetNamedString(L"text")),choice(l,L"motion",{L"rise",L"fade",L"drift"})};
            require(!row.text.empty()&&row.text.size()<=120&&row.start<row.end,"Invalid lyric time or text");
            require(row.area[2]>.04f&&row.area[3]>.04f&&row.area[0]+row.area[2]<=1.00001f&&row.area[1]+row.area[3]<=1.00001f,"Lyric area is outside viewport");
            require(t.lyrics.empty()||row.start>=t.lyrics.back().end,"Preview cues must be sorted and not overlap");
            if(l.HasKey(L"stamps")){
                auto starts=l.GetNamedArray(L"stamps");
                require(t.doom&&starts.Size()==row.text.size(),"Provide one start per DOOM glyph");
                for(auto const& value:starts){
                    float t0=valid(value.GetNumber(),0,900);
                    require((row.stamps.empty()?t0==row.start:t0>row.stamps.back())&&t0<row.end,
                            "DOOM glyphs need strictly increasing start times");
                    row.stamps.push_back(t0);
                }
            }
            t.lyrics.push_back(std::move(row));
        }
        if(t.doom){
            constexpr size_t lengths[]={6,7,5,4,4,6,6,3,4,4};
            require(t.lyrics.size()==std::size(lengths),"DOOM requires ten lines");
            for(size_t i=0;i<t.lyrics.size();++i){
                require(t.lyrics[i].stamps.size()==lengths[i],"Mismatch with DOOM lettering score");
                for(auto ch:t.lyrics[i].text) require(traceOf(ch)!=nullptr,"This performance needs a hand-drawn glyph in traces.h");
            }
        }
        return t;
    }
    Uniforms sample(unsigned w,unsigned h,int frame) const {
        return sampleTime(w,h,frame/60.f,(frame%4)/4.f);
    }
    // The player stretches the 40 s sweep over an entire track. Keep its
    // sub-frame time for shadow motion, even on long songs and slow seeks.
    Uniforms sampleTime(unsigned w,unsigned h,float seconds,float blend=0.f) const {
        float t=std::clamp(seconds,0.f,duration());
        auto right=std::lower_bound(keys.begin()+1,keys.end(),t,[](const Shot& s,float t){return s.at<t;});
        auto& a=right[-1]; auto& b=*right;
        float u=(t-a.at)/(b.at-a.at);
        if(!a.linear) u=u*u*(3-2*u);
        Uniforms p{{float(w),float(h),t,blend},{},{},grade,weather,flags};
        for(int i=0;i<4;i++){
            p.eye[i]=std::lerp(a.eye[i],b.eye[i],u);
            p.sun[i]=std::lerp(a.lighting[i],b.lighting[i],u);
        }
        // Relief reads stroke depth from the D2D surface and reuses the unused
        // inscription parameters for the four independent projection strengths.
        if(relief){
            p.inscription=projections;
            p.flags[0]=extinction; // The wall never reads the city block count.
        }
        else if(doom){
            p.flags[3]=2.f;
            for(size_t i=0;i<lyrics.size();++i){
                const auto& l=lyrics[i];
                if(t<l.start-.03f || t>=l.end+.16f)continue;
                float erode=std::clamp((t-l.end+.22f)/.38f,0.f,1.f);
                p.inscription={erode,i==0||i==9?1.f:0.f,0,0};
                break;
            }
        }
        p.grade[3]=p.sun[3];
        return p;
    }
};
