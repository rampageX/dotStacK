#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include "inspector_layout.h"
static float absf(float x){return x<0?-x:x;}
int main(void) {
    for(int viewport=950;viewport<=7680;viewport++){
        for(int ratio=0;ratio<=10;ratio++){
            float panel=inspector_width((float)viewport,ratio/10.0f);
            float available=workspace_available((float)viewport);
            assert(panel>=INSPECTOR_MIN_WIDTH&&available-panel>=PREVIEW_MIN_WIDTH-0.001f);
            int groups=inspector_groups(panel);
            float budget=inspector_group_budget(panel);
            float inner=budget-INSPECTOR_PAD_LEFT-INSPECTOR_PAD_RIGHT;
            assert(groups*inner+(groups-1)*INSPECTOR_GROUP_GAP+INSPECTOR_PAD_LEFT+INSPECTOR_PAD_RIGHT<=panel+0.001f);
            float control=inspector_control_width(budget);
            assert(control>=200&&control<=INSPECTOR_CONTROL_MAX);
            assert(control+INSPECTOR_RESET_WIDTH+INSPECTOR_CONTROL_GAP<=inner+0.001f);
            for(int fields=2;fields<=4;fields++){
                int n=inspector_columns(budget,fields);
                float width=inspector_field_width(budget,n);
                assert(n<=fields&&width>=94);
                assert(n*width+INSPECTOR_FIELD_GAP*(n-1)<=inner+0.001f);
            }
            float center=viewport-WORKSPACE_PAD-WORKSPACE_DIVIDER/2-panel;
            assert(absf(inspector_width((float)viewport,inspector_ratio_from_divider((float)viewport,center))-panel)<0.002f);
        }
    }
    assert(inspector_width(1920,INSPECTOR_DEFAULT_RATIO)>inspector_width(1180,INSPECTOR_DEFAULT_RATIO));
    assert(inspector_width(3840,INSPECTOR_DEFAULT_RATIO)>1000);
    assert(inspector_columns(inspector_width(1137,INSPECTOR_DEFAULT_RATIO),4)==2);
    assert(inspector_columns(inspector_width(1800,INSPECTOR_DEFAULT_RATIO),4)==4);
    assert(inspector_groups(inspector_width(3840,INSPECTOR_DEFAULT_RATIO))==2);
    assert(inspector_width(950,inspector_ratio_from_divider(950,-1000))==workspace_available(950)-PREVIEW_MIN_WIDTH);
    assert(inspector_width(950,inspector_ratio_from_divider(950,2000))==INSPECTOR_MIN_WIDTH);
    bool dragging=false;float grab=0;
    inspector_split_press(&dragging,&grab,2529,2529,true,true);
    assert(dragging&&grab==0);
    inspector_split_press(&dragging,&grab,2229,2529,true,true);
    assert(dragging&&grab==0);
    assert(inspector_width(3840,inspector_ratio_from_divider(3840,2229-grab))>1500);
    return 0;
}
