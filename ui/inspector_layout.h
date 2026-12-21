#ifndef DOTSTACK_INSPECTOR_LAYOUT_H
#define DOTSTACK_INSPECTOR_LAYOUT_H
/* All dimensions are CUI logical pixels. Reserve right scrollbar space. */
#define INSPECTOR_PAD_LEFT 8
#define INSPECTOR_PAD_RIGHT 18
#define INSPECTOR_FIELD_GAP 6
static float inspector_width(float viewport_width) {
    float w=viewport_width*0.34f;
    if(w<320)w=320;
    if(w>460)w=460;
    return w;
}
static int inspector_columns(float panel_width,int fields) {
    /* At least 94 logical px per compact field, versus CUI's 80 px minimum. */
    float inner=panel_width-INSPECTOR_PAD_LEFT-INSPECTOR_PAD_RIGHT;
    float min_field=fields==3?114.0f:94.0f;
    if(fields>2&&inner>=min_field*fields+INSPECTOR_FIELD_GAP*(fields-1))return fields;
    return fields<2?fields:2;
}
static float inspector_field_width(float panel_width,int columns) {
    return (panel_width-INSPECTOR_PAD_LEFT-INSPECTOR_PAD_RIGHT-INSPECTOR_FIELD_GAP*(columns-1))/columns;
}
#endif
