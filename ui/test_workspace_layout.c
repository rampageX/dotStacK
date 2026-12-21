/* Exercise the actual CUI grow/scroll solver on multiple logical viewport sizes. */
#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include <math.h>
#include <cui/cui.h>
#include <cui/cui_render.h>
#include "inspector_layout.h"
#include "inspector_controls.h"
#include <stdio.h>
#define near(a,b) do{float x_=(a),y_=(b);if(fabsf(x_-y_)>=1.1f)fprintf(stderr,"line %d: %.2f != %.2f\n",__LINE__,x_,y_);assert(fabsf(x_-y_)<1.1f);}while(0)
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
/* Real labeled control geometry, no substitute labels or mock layout solver. */
static void control_layout(cui_ctx *ui,float viewport,float panel){
    cui_set_viewport(ui,viewport,1080,1);
    cui_begin_frame(ui,1.0f/60);
    float group=inspector_group_budget(panel),width=inspector_control_width(group);
    char margin[24]="8192",gap[24]="1024",qp[24]="22",duration[24]="0";
    int choice=0;const char *items[]={"HEVC 10-bit","H.264 8-bit","AV1 10-bit"};
    cui_id margin_id,gap_id,field[5],reset[2],apply_id,apply_reset,color_reset;
    cui_column(ui,.width=CUI_FILL,.height=CUI_FILL,.pad=WORKSPACE_PAD,.gap=8){
        cui_row(ui,.width=CUI_FILL,.gap=8,.align=CUI_ALIGN_CENTER){
            margin_id=cui_make_id(ui,"margin");gap_id=cui_make_id(ui,"gap");
            spacing_fields(ui,margin,gap);
            apply_id=cui_make_id(ui,"Apply spacing");cui_button(ui,"Apply spacing");
            apply_reset=cui_make_id(ui,"spacing-reset");
            reset_button(ui,"spacing-reset","Reset spacing",false);
            cui_text(ui,"Space color",.color=CUI_COLOR_TEXT_SECONDARY);
            cui_color color=CUI_RGBA(0x000000ff);cui_color_picker(ui,"color",&color);
            char hex[24]="000000";cui_input(ui,"hex",hex,24,.width=CUI_PX(96),.prefix="#");
            cui_button(ui,"Apply color");color_reset=cui_make_id(ui,"color-reset");reset_button(ui,"color-reset","Reset color",false);
        }
        cui_column(ui,.width=CUI_PX(group-INSPECTOR_PAD_LEFT-INSPECTOR_PAD_RIGHT),.gap=7){
            inspector_label(ui,"Video encoder");
            inspector_control_row(ui){field[0]=cui_make_id(ui,"codec");cui_select(ui,"codec",items,3,&choice,.width=CUI_PX(width));}
            inspector_label(ui,"Quality (QP)");
            inspector_control_row(ui){
                field[1]=cui_make_id(ui,"qp");cui_input(ui,"qp",qp,24,.width=CUI_PX(width));
                reset[0]=cui_make_id(ui,"qp-reset");
                reset_button(ui,"qp-reset","Reset QP",false);
            }
            inspector_label(ui,"Audio output");
            inspector_control_row(ui){
                field[2]=cui_make_id(ui,"audio");cui_select(ui,"audio",items,3,&choice,.width=CUI_PX(width));
                reset[1]=cui_make_id(ui,"audio-reset");
                reset_button(ui,"audio-reset","Reset audio",false);
            }
            inspector_label(ui,"Output duration");
            inspector_control_row(ui){field[3]=cui_make_id(ui,"duration");cui_input(ui,"duration",duration,24,.width=CUI_PX(width));}
            inspector_label(ui,"Duration policy");
            inspector_control_row(ui){field[4]=cui_make_id(ui,"policy");cui_select(ui,"policy",items,3,&choice,.width=CUI_PX(width));}
        }
    }
    cui_end_frame(ui);
    cui_rect m=cui_get_rect(ui,margin_id),g=cui_get_rect(ui,gap_id),a=cui_get_rect(ui,apply_id),ar=cui_get_rect(ui,apply_reset);
    near(m.w,SPACING_VALUE_WIDTH);near(g.w,m.w);near(m.y+m.h/2,g.y+g.h/2);near(a.y+a.h/2,ar.y+ar.h/2);
    cui_rect cr=cui_get_rect(ui,color_reset);assert(cr.x+cr.w<=viewport-WORKSPACE_PAD+1.1f);
    cui_rect ref=cui_get_rect(ui,field[0]);near(ref.w,width);
    for(int i=1;i<5;i++){cui_rect f=cui_get_rect(ui,field[i]);near(f.x,ref.x);near(f.w,ref.w);}
    for(int i=0;i<2;i++){cui_rect f=cui_get_rect(ui,field[i+1]),r=cui_get_rect(ui,reset[i]);near(r.x,f.x+f.w+INSPECTOR_CONTROL_GAP);near(r.w,INSPECTOR_RESET_WIDTH);near(r.y+r.h/2,f.y+f.h/2);}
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
    control_layout(ui,950,320);control_layout(ui,1558,515);control_layout(ui,3840,1294);
    cui_destroy(ui);cui_sw_destroy(sw);return 0;
}
