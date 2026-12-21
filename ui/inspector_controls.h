#ifndef DOTSTACK_INSPECTOR_CONTROLS_H
#define DOTSTACK_INSPECTOR_CONTROLS_H
#include <cui/cui.h>
#include "inspector_layout.h"
/* Put the label ABOVE the row, not inside the CUI field: otherwise the
   row's center is the center of label + control, not the control itself. */
#define inspector_control_row(ui) cui_row(ui,.width=CUI_FILL,.gap=INSPECTOR_CONTROL_GAP,.align=CUI_ALIGN_CENTER)
static void inspector_label(cui_ctx *ui,const char *label){
    cui_text(ui,label,.width=CUI_FILL);
}
static bool reset_button(cui_ctx *ui,const char *id,const char *tip,bool disabled){
    bool hit=false;
    cui_box(ui,.id=id,.width=CUI_PX(INSPECTOR_RESET_WIDTH),.align=CUI_ALIGN_CENTER){
        cui_push_id(ui,id);
        hit=cui_icon_button(ui,CUI_ICON_ROTATE_CCW,.size=CUI_SIZE_SM,.width=CUI_PX(INSPECTOR_RESET_WIDTH),.tooltip=tip,.disabled=disabled);
        cui_pop_id(ui);
    }
    return hit;
}
static void spacing_fields(cui_ctx *ui,char *margin,char *gap){
    cui_text(ui,"Margin (px)",.color=CUI_COLOR_TEXT_SECONDARY);
    cui_input(ui,"margin",margin,24,.width=CUI_PX(SPACING_VALUE_WIDTH));
    cui_text(ui,"Gap (px)",.color=CUI_COLOR_TEXT_SECONDARY);
    cui_input(ui,"gap",gap,24,.width=CUI_PX(SPACING_VALUE_WIDTH));
}
#endif
