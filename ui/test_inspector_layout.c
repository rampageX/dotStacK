#ifdef NDEBUG
#undef NDEBUG
#endif
#include <assert.h>
#include "inspector_layout.h"
int main(void) {
    for(int viewport=950;viewport<=3840;viewport++){
        float panel=inspector_width((float)viewport);
        assert(panel>=320&&panel<=460);
        for(int fields=2;fields<=4;fields++){
            int n=inspector_columns(panel,fields);
            float width=inspector_field_width(panel,n);
            assert(n<=fields&&width>=94);
            assert(n*width+INSPECTOR_FIELD_GAP*(n-1)+INSPECTOR_PAD_LEFT+INSPECTOR_PAD_RIGHT<=panel+0.001f);
        }
    }
    assert(inspector_columns(inspector_width(1137),4)==2);
    assert(inspector_columns(inspector_width(1800),4)==4);
    return 0;
}
