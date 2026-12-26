#pragma once
// Metre-scale, right-handed cross products. The camera looks along positive Z.
struct P3 {
    float x,y,z;
    P3 operator+(P3 b)const{return{x+b.x,y+b.y,z+b.z};}
    P3 operator-(P3 b)const{return{x-b.x,y-b.y,z-b.z};}
    P3 operator*(float s)const{return{x*s,y*s,z*s};}
    V4 vec(float d=0)const{return {x,y,z,d};}
};
inline P3 point3(V4 a){return {a[0],a[1],a[2]};}
inline float dot3(P3 a,P3 b){return a.x*b.x+a.y*b.y+a.z*b.z;}
inline P3 cross3(P3 a,P3 b){return {a.y*b.z-a.z*b.y,a.z*b.x-a.x*b.z,a.x*b.y-a.y*b.x};}
inline P3 unit(P3 a){return a*(1.f/sqrtf(max(.000001f,dot3(a,a))));}

struct BlockVertex {P3 pos,n; float mat;};
struct District {
    static constexpr float tau=6.2831853f;
    static constexpr P3 X{1,0,0},Y{0,1,0},Z{0,0,1};
    enum Surface {Cast,Iron,Amber,Windows,Ochre,Basin,Patina,Stripes,White};
    vector<BlockVertex> triangles;
    void quad(P3 a,P3 b,P3 c,P3 d,int mat){
        P3 n=unit(cross3(b-a,c-a));
        for(P3 v:{a,b,c,a,c,d})triangles.push_back({v,n,float(mat)});
    }
    void oriented(P3 p,P3 a,P3 b,P3 c,int mat=Cast){
        for(int i=0;i<3;i++){
            for(int s:{-1,1}){
                auto f=p+c*(s*.5f);
                auto u=a*(s*.5f),v=b*.5f;
                quad(f-u-v,f+u-v,f+u+v,f-u+v,mat);
            }
            auto t=a;a=b;b=c;c=t;
        }
    }
    void box(float x,float y,float z,float w,float h,float d,int mat=Cast){
        oriented({x,y,z},X*w,Y*h,Z*d,mat);
    }
    void beam(P3 a,P3 b,float r,int mat=Iron,float height=0){
        auto c=b-a;
        P3 dir=unit(c);
        P3 across=unit(cross3(abs(dir.y)<.96f?Y:X,dir));
        oriented((a+b)*.5f,across*r,cross3(dir,across)*(height==0?r:height),c,mat);
    }
    void ring(P3 p,P3 u,P3 v,float inner,float outer,float depth,int n,int mat=Cast){
        P3 axis=unit(cross3(u,v))*(depth*.5f);
        auto offset=[&](int i){return u*cosf(tau*i/n)+v*sinf(tau*i/n);};
        for(int i=0;i<n;i++){
            auto a=offset(i),b=offset((i+1)%n);
            for(int s:{-1,1}){
                P3 f=p+axis*float(s);
                auto l=s==1?a:b,r=s==1?b:a;
                quad(f+l*inner,f+l*outer,f+r*outer,f+r*inner,mat);
                auto w=s==1?outer:inner;
                quad(p+l*w-axis,p+r*w-axis,p+r*w+axis,p+l*w+axis,mat);
            }
        }
    }
    void mast(float x,float y,float z,float h){
        box(x,y+h*.5f,z,.16f,h,.16f,Iron);
        box(x,y+h*.29f,z,.47f,h*.57f,.47f,Iron);
        for(int i=0;i<4;i++)box(x,y+h*(.33f+.1f*i),z,.88f,.093f,.72f);
        box(x,y+h,z,.27f,.29f,.27f,Amber);
    }
    void rail(P3 a,P3 b){
        auto d=b-a; int n=max(1,int(sqrtf(dot3(d,d))/2.8f));
        for(float y:{.49f,1.06f})beam(a+Y*y,b+Y*y,.061f);
        for(int i=0;i<=n;++i){P3 p=a+d*(float(i)/n);beam(p,p+Y*1.10f,.074f);}
    }
    void wire(P3 a,P3 b,float sag,float r=.06f){
        auto p=a;
        for(int i=1;i<=28;i++){
            float t=i/28.f;auto q=a+(b-a)*t-Y*(sag*4*t*(1-t));
            beam(p,q,r);p=q;
        }
    }
    void skyline(){
        mt19937 rng(471);
        for(int i=-19;i<=19;++i){
            float x=i*6.33f,z=78+(rng()%42),h=32+(rng()%30);
            box(x,h*.5f-26,z,4.f+float(rng()%7),h,6.7f,i%3?Windows:Cast);
            if(i%4==1)mast(x,h-26,z,8);
        }
    }
    void habitat(){
        // Cantilevered cells. Sunken joints, window recesses and utility spines.
        skyline();
        for(int sign:{-1,1})for(int i=0;i<4;++i){
            float x=sign*(17.f+(i%2)*3.f),z=i*18.f;
            int n=7+((i+sign+4)%3);
            box(x+sign*4,17,z,10,88,13,Windows);
            box(x+sign*8,19,z,3,94,16,Cast);
            for(int j=0;j<n;++j){
                float y=5.65f*j+1.5f+sign*1.35f;
                float edge=sign*(9.1f+float((i*2+j*3+(sign+1))%5));
                float mid=(edge+x+sign*6)*.5f,w=abs(mid-edge)*2;
                box(mid,y,z,w,4.97f,14.6f);
                box(mid,y+.29f,z-7.37f,w-.97f,2.87f,.18f,Windows);
                for(float dy:{-1.6f,2.02f})box(mid,y+dy,z-7.96f,w-.3f,.42f,1.45f);
                box(edge-sign*.04f,y+.42f,z,.21f,2.45f,12.6f,Windows);
                box(edge-sign*.45f,y-1.12f,z,1.1f,.57f,13.9f);
                for(int k=-2;k<=2;k++)
                    box(edge-sign*.19f,y+.35f,z+k*2.5f,.46f,2.97f,.34f);
                if((j+i)%3==1)box(mid,y-1.95f,z-7.41f,w*.75f,.139f,.1f,Ochre);
            }
            mast(x,5.65f*(n-1)+2,z,11);
            wire({x,28,z},{-x,31,z+7},6);
        }
        for(int k=0;k<3;k++){
            float y=13+k*7,z=15+k*16;
            box(0,y,z,34,2.66f,4.8f);
            box(0,y+.5f,z-2.47f,27,.68f,.2f,Windows);
            rail({-13,y+1.34f,z-2.2f},{13,y+1.34f,z-2.2f});
        }
        box(0,-.2f,6,110,.4f,180,Patina);
        for(int s:{-1,1}){
            box(s*6,1.4f,12,3.2f,2.8f,88,Cast);
            for(int i=0;i<4;i++)box(s*(6.8f-i*.86f),.07f,12,.21f,.29f,86,Iron);
            rail({4.47f*s,2.8f,-19},{4.47f*s,2.8f,53});
        }
    }
    void oculus(){
        // An open circular roof carried by paired radial buttresses.
        P3 o{2,22,6};
        ring(o,X,Z,10,32,3.4f,96);
        ring(o-Y*2.06f,X,Z,10.36f,19,.79f,96,Iron);
        ring(o-Y*2.49f,X,Z,10.74f,11.03f,.16f,96,Amber);
        ring(o+Y*2.6f,X,Z,10.12f,13,2.3f,96);
        for(int i=0;i<44;++i){
            float a=i*tau/44;
            P3 d{cosf(a),0,sinf(a)},u=cross3(Y,d);
            oriented(o+d*21-Y*3.15f,u*.68f,Y*1.8f,d*18.f);
            if(i%2==0){
                oriented(o+d*19-Y*16,u*3.5f,Y*29,d*4.8f);
                oriented(o+d*16.5f-Y*17,u*.35f,Y*29,d*.52f,Iron);
                if(i%6==0)wire(o+d*13-Y*3,o+u*14-Y*4,4.85f,.043f);
            }
        }
        ring(o-Y*15,X,Z,15.72f,21,.97f,72);
        for(int i=0;i<3;i++){
            float r=15.94f+i*.47f;
            ring(o-Y*(14.5f-i*.54f),X,Z,r,r+.072f,.066f,96,Iron);
        }
    }
    void viaduct(){
        skyline();
        // Incomplete elevated rail deck over the floodplain.
        for(int i=-3;i<=8;i++){
            float x=i*14.f,z=i*8.f+18;
            float h=22.5f;
            box(x,h-18,z,3.3f,35,4.4f);
            box(x,h-27.5f,z,4.2f,12.8f,5.5f,Patina);
            box(x,h-21,z,4.22f,.54f,5.51f,Ochre);
            for(int d:{-1,1}){
                box(x+d*1.36f,h-12,z-2.32f,.41f,19,.55f,Iron);
                box(x+d*1.36f,h-7,z-2.65f,.17f,.7f,.21f,i%2?Iron:Amber);
            }
            box(x,h-4,z,5,7,5);
            box(x,h-.61f,z,6.2f,1.4f,7);
            for(float dir:{-1,1})beam({x,h-7,z},{x+dir*5.4f,h-1,z+dir*3},2.8f,Cast,1.48f);
            if(i==1)continue;
            P3 a{x,h,z},b{x+14,h,z+8};
            beam(a,b,6.6f,Cast,2.15f);
            beam(a+Y,b+Y,7.3f,Cast,.51f);
            beam(a-Z*3.58f,b-Z*3.58f,.61f,Stripes,.33f);
            rail(a+Y*1.3f-Z*3.55f,b+Y*1.3f-Z*3.55f);
            if(i%2==0)mast(x,h+1.2f,z,6.25f);
        }
        for(int k=0;k<4;k++)wire({14,23.f,26.f+k},{28,23.f,34.f+k},7.3f+k*2.15f);
        for(int i=0;i<3;i++){
            float x=-24+i*9,z=53+i*5;
            box(x,10,z,6,62-i*6,7,Cast);
            box(x,31,z,6.2f,1,7.2f,Ochre);
        }
        box(0,-10,18,350,.5f,300,Basin);
    }
    void cistern(){
        // Submerged hypostyle hall with chamfered column heads and slit skylights.
        for(int j=0;j<9;j++){
            float z=-11+j*9.f;
            for(float x:{-28.f,-17.f,-7.f,7.f,17.f,28.f}){
                box(x,4,z,3.6f,18,4.1f);
                box(x,1,z,4.1f,2.46f,4.6f,Patina);
                box(x,2.45f,z,3.68f,.45f,4.33f,Ochre);
                for(int i=0;i<6;i++)box(x,11.2f+i*.47f,z,4+i*.98f,.5f,4.5f+i*.79f);
                if(j%2==0)box(x,8.87f,z-2.099f,.16f,3,.2f,Amber);
            }
            box(0,14.88f,z,80,2.1f,7.8f);
            if(j%2==0)wire({-8,13,z},{9,12.f,z},2.1f);
        }
        box(0,-.11f,15,220,.2f,240,Basin);
        box(2,.2f,6,2.57f,.69f,59,Cast);
        rail({3.17f,.55f,-23},{3.17f,.55f,35});
    }
    void relay(){
        skyline();
        // Twin upright rings carried by massive split piers, above the last habitable roof.
        P3 hub{8,17,10};
        ring(hub,X,Y,10.8f,14.55f,5.8f,128);
        ring(hub-Z*2.87f,X,Y,11.84f,13.43f,.36f,128,Iron);
        ring(hub-Z*3.09f,X,Y,12.19f,12.27f,.13f,128,Amber);
        ring(hub+Z*7.4f,X,Y,9.6f,13.35f,3.2f,128);
        for(int i=0;i<48;i++){
            float a=i*tau/48;
            P3 d{cosf(a),sinf(a),0};
            oriented(hub+d*13.f-Z*3.28f,cross3(d,Z)*.23f,d*2.74f,Z*.63f,Cast);
            if(i%3==0)oriented(hub+d*12.f+Z*3,cross3(d,Z)*1.11f,d*2.34f,Z*9,Iron);
        }
        for(int i:{-1,1}){
            float x=8+i*10.5f;
            box(x,-4,12,5,25,14);
            box(x,-1,4.65f,3.5f,17,1.99f,Windows);
            box(x,7.6f,4.65f,3.5f,.55f,2,Ochre);
            mast(x+i*8,3,12,29);
            wire({x+i*8,28,12},{x+i*23,2,19},7.3f);
        }
        box(8,-1,14,55,7,21);
        box(-21,6,4,10,43,15,Windows);
        for(int k=-2;k<=2;k++)box(-21+k*2,7,-3.69f,.22f,41,.47f,Cast);
        for(float x:{-10.5f,26.5f})box(x,-8.3f,12,3.2f,20,7.5f);
        for(int k=-7;k<=7;k++){
            box(8+k*3.31f,-1,3.35f,.66f,6.6f,.57f);
            box(8+k*3.31f,1.37f,2.99f,.15f,.28f,.26f,k%4==0?Amber:Iron);
        }
        for(float x:{-3.86f,19.86f})for(int j=0;j<12;j++){
            box(x,-10.f+j*1.36f,3.46f,1.1f,.17f,.77f,Iron);
        }
        box(8,.53f,3.228f,55,.56f,.72f,Iron);
        mast(-20,27,5,13);
        for(int i=0;i<3;i++)wire({-20,29.f+i,5},{-9.5f,17.f+i,12},4.f+i*2);
        rail({-19,2.5f,3.8f},{35,2.5f,3.8f});
        box(0,-13,10,360,.32f,360,Basin);
    }
    void spillway(){
        skyline();
        for(int d:{-1,1}){
            for(int i=0;i<12;i++){
                float z=61-i*7.8f;
                float x=d*(18.f+.79f*i);
                float top=26-1.78f*i;
                box(x,top-23,z,17,46,7.81f);
                box(x,top-.8f,z-3.94f,16,.46f,.14f,Windows);
                box(x-d*8.53f,top-2,z,.31f,1.5f,6.8f,Stripes);
                for(int j=0;j<4;j++)box(x-d*(8.87f+.85f*j),top-8-j*3,z,.93f,13,7.71f);
                if(i%3==0)mast(x-d*7,top,z,7.9f);
                rail({x-d*8,top,z-3.8f},{x-d*8,top,z+3.8f});
                if(i%4==1)box(x+d*15,top-2,z,12,45,14,Windows);
            }
            float x=14.f*d;
            box(x,9,53,10,60,18);
            box(x,21,43.7f,8,34,.8f,Windows);
            box(x,22,43.13f,5,38,.85f);
            box(x,14,42.55f,.37f,18,.24f,Amber);
            mast(x,41,53,13);
        }
        box(0,14,58,20,8,14);
        for(int s:{-1,1}){
            box(s*26,1,29,10,51,61,Patina);
            for(int i=0;i<9;i++){
                float x=(12+i*.77f)*s,z=31-i*7.8f,y=17-i*1.78f;
                box(x,y,z,3.65f,1.05f,6.1f,Patina);
                box(x,y+.81f,z,2.4f,.61f,4.7f,Windows);
                for(int j=0;j<3;j++)box(x+s*(2.05f+j*.51f),y-.24f,z,.38f,.38f,7.66f,Iron);
                if(i%2==0)wire({x,y+3,z},{x+float(s)*1.54f,y-.56f,z-15.6f},1.4f);
            }
            for(int j=0;j<9;j++)box(s*(9.66f+j*1.07f),21,42.13f,.382f,34,1.6f,Iron);
        }
        box(0,18,57,22,.89f,18,Iron);
        for(int i=-5;i<=5;++i)box(i*1.73f,13,50.5f,.62f,7.7f,2,Patina);
        box(0,-11.2f,7,390,.4f,400,Basin);
        for(int i=0;i<3;i++){
            float z=2+i*15, y=3+i*3;
            box(0,y,z,48,1.39f,3.6f);
            box(0,y-.53f,z-1.9f,42,.15f,.21f,Iron);
            rail({-18,y+.7f,z-1.6f},{18,y+.7f,z-1.6f});
        }
    }
    explicit District(int id){
        switch(id){
            case 3: habitat(); break;
            case 4: oculus(); break;
            case 5: viaduct(); break;
            case 6: cistern(); break;
            case 7: relay(); break;
            case 8: spillway(); break;
        }
    }
};
