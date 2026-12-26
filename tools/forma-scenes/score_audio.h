#pragma once
#include <mmsystem.h>
#pragma comment(lib,"winmm.lib")

// Local preview soundtrack only. Never resolve a filename from a theme.
struct ScoreAudio {
    HWAVEOUT output=nullptr;
    WAVEHDR part{};
    vector<char> pcm;
    bool unavailable=false;
    static constexpr int rate=48000, frames=40*rate;
    bool load(){
        if(!pcm.empty())return true;
        wchar_t exe[4096]{};
        GetModuleFileNameW(nullptr,exe,4096);
        ifstream file(filesystem::path(exe).parent_path()/L"audio/FaultLine.wav",ios::binary|ios::ate);
        if(!file||file.tellg()!=frames*4+44)return false;
        file.seekg(0);
        char head[44]{};file.read(head,44);
        if(!file||memcmp(head,"RIFF",4)||memcmp(head+8,"WAVEfmt ",8)||memcmp(head+36,"data",4))return false;
        WAVEFORMATEX fmt{WAVE_FORMAT_PCM,2,rate,4*rate,4,16,0};
        if(memcmp(&fmt,head+20,16))return false;
        vector<char> content(frames*4);
        if(!file.read(content.data(),content.size()))return false;
        pcm=std::move(content);return true;
    }
    void stop(){
        if(!output)return;
        waveOutReset(output);
        if(part.dwFlags&WHDR_PREPARED)waveOutUnprepareHeader(output,&part,sizeof part);
        waveOutClose(output);output=nullptr;part={};
    }
    void update(bool play,double at,bool seek){
        if(!play||seek)stop();
        if(!play||output||unavailable||at>=40.)return;
        WAVEFORMATEX fmt{WAVE_FORMAT_PCM,2,rate,4*rate,4,16,0};
        if(!load()||waveOutOpen(&output,WAVE_MAPPER,&fmt,0,0,CALLBACK_NULL)!=MMSYSERR_NOERROR){
            output=nullptr;unavailable=true;return;
        }
        const int offset=4*clamp(int(at*rate),0,frames-1);
        part.lpData=pcm.data()+offset;
        part.dwBufferLength=DWORD(pcm.size()-offset);
        if(waveOutPrepareHeader(output,&part,sizeof part)!=MMSYSERR_NOERROR||
           waveOutWrite(output,&part,sizeof part)!=MMSYSERR_NOERROR){stop();unavailable=true;}
    }
    ~ScoreAudio(){stop();}
};
