/* Exercise the actual CUI grow/scroll solver on multiple logical viewport sizes. */
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include <math.h>
#include <cui/cui.h>
#include <cui/cui_render.h>
#include "inspector_layout.h"
static void near(float a,float b){assert(fabsf(a-b)<1.1f);}
static void layout(cui_ctx *ui,float w,float h,float ratio){
    cui_set_viewport(ui,w,h,1);
    cui_begin_frame(ui,1.0f/60);
    float panel=inspector_width(w,ratio);
    cui_id preview=0,inspector=0,scroll=0,split=0,groups=0,left=0,right=0;
    cui_column(ui,.width=CUI_FILL,.height=CUI_FILL,.pad=WORKSPACE_PAD,.gap=8){
        for(int i=0;i<3;i++)cui_canvas(ui,NULL,CUI_FILL,CUI_PX(36),NULL,NULL,0);
        cui_row(ui,.width=CUI_FILL,.height=CUI_FILL,.gap=0){
            cui_column(ui,.width=CUI_FILL,.height=CUI_FILL,.gap=5){
                preview=cui_make_id(ui,"preview");cui_canvas(ui,"preview",CUI_FILL,CUI_FILL,NULL,NULL,0);
                for(int i=0;i<3;i++)cui_canvas(ui,NULL,CUI_FILL,CUI_PX(28),NULL,NULL,0);
            }
            split=cui_make_id(ui,"split");cui_canvas(ui,"split",CUI_PX(WORKSPACE_DIVIDER),CUI_FILL,NULL,NULL,0);
            inspector=cui_make_id(ui,"inspector");
            cui_column(ui,.id="inspector",.width=CUI_PX(panel),.height=CUI_FILL,.gap=5){
                cui_canvas(ui,NULL,CUI_FILL,CUI_PX(36),NULL,NULL,0);
                scroll=cui_make_id(ui,"scroll");
                cui_scroll(ui,.id="scroll",.width=CUI_FILL,.height=CUI_FILL){
                    cui_column(ui,.width=CUI_FILL,.gap=7,.pad=8,.pad_left=INSPECTOR_PAD_LEFT,.pad_right=INSPECTOR_PAD_RIGHT){
                        groups=cui_make_id(ui,"groups");
                        cui_box(ui,.id="groups",.dir=inspector_groups(panel)==2?CUI_ROW:CUI_COLUMN,.width=CUI_FILL,.gap=INSPECTOR_GROUP_GAP){
                            left=cui_make_id(ui,"left");cui_canvas(ui,"left",CUI_FILL,CUI_PX(250),NULL,NULL,0);
                            right=cui_make_id(ui,"right");cui_canvas(ui,"right",CUI_FILL,CUI_PX(250),NULL,NULL,0);
                        }
                    }
                }
            }
        }
        cui_canvas(ui,NULL,CUI_FILL,CUI_PX(30),NULL,NULL,0);
    }
    cui_end_frame(ui);
    cui_rect p=cui_get_rect(ui,preview),i=cui_get_rect(ui,inspector),s=cui_get_rect(ui,scroll),d=cui_get_rect(ui,split);
    cui_rect g=cui_get_rect(ui,groups),l=cui_get_rect(ui,left),r=cui_get_rect(ui,right);
    near(p.x,WORKSPACE_PAD);near(i.x+i.w,w-WORKSPACE_PAD);near(i.w,panel);
    near(p.x+p.w,d.x);near(d.x+d.w,i.x);near(d.w,WORKSPACE_DIVIDER);
    assert(p.h>0&&s.h>0);near(i.y+i.h,h-WORKSPACE_PAD-30-8);
    near(s.y+s.h,i.y+i.h);near(g.w,panel-INSPECTOR_PAD_LEFT-INSPECTOR_PAD_RIGHT);
    if(inspector_groups(panel)==2){near(l.y,r.y);near(l.x+l.w+INSPECTOR_GROUP_GAP,r.x);near(l.w,r.w);}
    else{near(l.x,r.x);near(l.y+l.h+INSPECTOR_GROUP_GAP,r.y);}
}
int main(void){
    cui_sw_renderer *sw=cui_sw_create();assert(sw);
    cui_ctx *ui=cui_create(&(cui_ctx_desc){.renderer=cui_sw_iface(sw),.theme=CUI_THEME_DARK});assert(ui);
    layout(ui,950,600,INSPECTOR_DEFAULT_RATIO);
    layout(ui,1180,760,INSPECTOR_DEFAULT_RATIO);
    layout(ui,1920,1080,INSPECTOR_DEFAULT_RATIO);
    layout(ui,3840,2160,INSPECTOR_DEFAULT_RATIO);
    layout(ui,1920,1080,0.60f);
    layout(ui,950,600,0.60f);
    cui_destroy(ui);cui_sw_destroy(sw);return 0;
}
