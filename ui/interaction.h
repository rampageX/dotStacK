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
