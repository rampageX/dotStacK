#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include "interaction.h"
int main(void){
    spacing_request spacing={0};assert(!spacing_ready(&spacing,false));
    spacing_queue(&spacing,12,20);assert(!spacing_ready(&spacing,true));
    spacing_queue(&spacing,6,8);assert(spacing_ready(&spacing,false)&&spacing.margin==6&&spacing.gap==8);
    spacing.pending=false;assert(!spacing_ready(&spacing,false));
    preview_seek s={0};
    assert(!seek_ready(&s,false,500));
    seek_request(&s,false,12,1000);
    assert(!seek_ready(&s,false,1179));
    seek_request(&s,false,20,1179);
    assert(!seek_ready(&s,false,1358));
    assert(!seek_ready(&s,true,1500));
    assert(seek_ready(&s,false,1500)&&s.frame==20&&!s.source);
    seek_request(&s,true,4,1501);assert(seek_ready(&s,false,1681)&&s.source&&s.frame==4);
    s.pending=false;assert(!seek_ready(&s,false,1800));
    int64_t ms;char text[24];assert(seconds_ms("1.25",&ms)&&ms==1250);
    assert(seconds_ms("-0.125",&ms)&&ms==-125);format_seconds(text,ms);assert(!strcmp(text,"-0.125"));
    format_seconds(text,30000);assert(!strcmp(text,"30"));format_seconds(text,0);assert(!strcmp(text,"0"));
    assert(!seconds_ms("NaN",&ms)&&!seconds_ms("abc",&ms)&&!seconds_ms("10x",&ms));
    assert(fps_preset(0,1)==0&&fps_preset(24000,1001)==1&&fps_preset(48,1)==FPS_CUSTOM);
    return 0;
}
