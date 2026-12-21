#ifndef DOTSTACK_INTERACTION_H
#define DOTSTACK_INTERACTION_H
#include <stdint.h>
#include <stdbool.h>
#include <stdlib.h>
#include <math.h>
#include <stdio.h>
#include <string.h>
typedef struct { bool pending; int64_t margin,gap; } spacing_request;
static void spacing_queue(spacing_request *s,int64_t margin,int64_t gap){s->pending=true;s->margin=margin;s->gap=gap;}
static bool spacing_ready(const spacing_request *s,bool busy){return s->pending&&!busy;}
typedef struct { bool pending,source; uint32_t frame; uint64_t changed; } preview_seek;
static void seek_request(preview_seek *s,bool source,uint32_t frame,uint64_t now){
    s->pending=true;s->source=source;s->frame=frame;s->changed=now;
}
static bool seek_ready(const preview_seek *s,bool busy,uint64_t now){
    return s->pending&&!busy&&now-s->changed>=180;
}
/* Hit shared separators before tile interiors, including the whole configured gap.
   Axis 0 moves x (vertical line), axis 1 moves y (horizontal line). */
typedef struct { int slot,axis; uint32_t edge; } tile_edge_hit;
static tile_edge_hit tile_edge_at(const uint32_t rects[4][4],unsigned count,unsigned selected,
    uint32_t width,uint32_t height,uint32_t margin,uint32_t gap,float x,float y,float xt,float yt){
    tile_edge_hit hit={-1,0,0};float best=1e30f;
    if(!count||count>4||xt<=0||yt<=0||x<0||y<0||x>=width||y>=height)return hit;
    for(int axis=0;axis<2;axis++){
        float v=axis?y:x,t=axis?x:y,tol=axis?yt:xt;
        for(unsigned i=0;i<count;i++)for(unsigned j=0;j<count;j++){
            if(i==j)continue;
            const uint32_t *a=rects[i],*b=rects[j];int orth=1-axis;
            uint32_t end=a[axis]+a[axis+2],start=b[axis];
            uint32_t lo=a[orth]>b[orth]?a[orth]:b[orth];
            uint32_t ae=a[orth]+a[orth+2],be=b[orth]+b[orth+2],hi=ae<be?ae:be;
            if(start<end||start-end!=gap||lo>=hi||t<lo||t>hi||v<end-tol||v>start+tol)continue;
            float score=fabsf(v-((float)end+start)/2)/tol;
            if(score<best){best=score;hit=(tile_edge_hit){(int)(selected==j?j:i),axis,selected==j?start:end};}
        }
    }
    if(hit.slot>=0)return hit;
    /* Custom rectangles may leave extra blank space. Their interior edges
       remain independently adjustable; do not turn outer margins into splits. */
    for(unsigned i=0;i<count;i++)for(int axis=0;axis<2;axis++){
        const uint32_t *r=rects[i];int orth=1-axis;
        float v=axis?y:x,t=axis?x:y,tol=axis?yt:xt;
        uint32_t limit=axis?height:width;
        if(t<r[orth]||t>r[orth]+r[orth+2])continue;
        for(int end=0;end<2;end++){
            uint32_t edge=r[axis]+(end?r[axis+2]:0);
            if(edge<=margin||edge>=limit-margin)continue;
            float score=fabsf(v-edge)/tol;
            if(score<=1&&(score<best||(score==best&&i==selected))){best=score;hit=(tile_edge_hit){(int)i,axis,edge};}
        }
    }
    return hit;
}
static const uint32_t fps_presets[][2]={{0,1},{24000,1001},{24,1},{25,1},{30000,1001},{30,1},{50,1},{60000,1001},{60,1}};
#define FPS_CUSTOM ((int)(sizeof(fps_presets)/sizeof(fps_presets[0])))
static int fps_preset(uint32_t n,uint32_t d){
    for(int i=0;i<FPS_CUSTOM;i++)if(n==fps_presets[i][0]&&d==fps_presets[i][1])return i;
    return FPS_CUSTOM;
}
static bool seconds_ms(const char *str,int64_t *out){
    char *end;double n=strtod(str,&end);
    if(end==str||*end||!isfinite(n)||fabs(n)>1000000000.0)return false;
    *out=(int64_t)llround(n*1000.0);return true;
}
static void format_seconds(char *dst,int64_t ms){
    snprintf(dst,24,"%.3f",(double)ms/1000.0);
    char *end=dst+strlen(dst)-1;
    while(end>dst&&*end=='0')*end--=0;
    if(*end=='.')*end=0;
}
#endif
