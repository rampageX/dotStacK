#ifndef DOTSTACK_INSPECTOR_LAYOUT_H
#define DOTSTACK_INSPECTOR_LAYOUT_H
#include <stdbool.h>
/* Logical pixels. Reserve the overlay scrollbar gutter inside the inspector. */
#define WORKSPACE_PAD 12.0f
#define WORKSPACE_DIVIDER 10.0f
#define INSPECTOR_DEFAULT_RATIO 0.34f
#define INSPECTOR_MIN_WIDTH 320.0f
#define PREVIEW_MIN_WIDTH 390.0f
#define INSPECTOR_PAD_LEFT 8
#define INSPECTOR_PAD_RIGHT 18
#define INSPECTOR_FIELD_GAP 6
#define INSPECTOR_GROUP_GAP 12.0f
#define INSPECTOR_WIDE_THRESHOLD 720.0f
#define INSPECTOR_RESET_WIDTH 30.0f
#define INSPECTOR_CONTROL_GAP 6.0f
#define INSPECTOR_CONTROL_MAX 420.0f
#define SPACING_VALUE_WIDTH 84.0f
static float workspace_available(float viewport_width) {
    float w=viewport_width-2*WORKSPACE_PAD-WORKSPACE_DIVIDER;
    return w>0?w:0;
}
static float inspector_width(float viewport_width,float ratio) {
    float available=workspace_available(viewport_width);
    float min=INSPECTOR_MIN_WIDTH;
    float max=available-PREVIEW_MIN_WIDTH;
    if(max<min){/* Defensive for minimized / unusually small DPI transient. */
        min=available*0.45f;max=available*0.60f;
    }
    float w=available*ratio;
    if(w<min)w=min;
    if(w>max)w=max;
    return w;
}
static float inspector_ratio_from_divider(float viewport_width,float divider_center) {
    float available=workspace_available(viewport_width);
    if(available<=0)return INSPECTOR_DEFAULT_RATIO;
    float desired=viewport_width-WORKSPACE_PAD-WORKSPACE_DIVIDER/2-divider_center;
    return inspector_width(viewport_width,desired/available)/available;
}
/* CUI canvas pressed remains true while captured. Preserve the initial grab offset. */
static void inspector_split_press(bool *dragging,float *grab,float mouse_x,float center,bool pressed,bool down) {
    if(!*dragging&&pressed&&down){*dragging=true;*grab=mouse_x-center;}
}
static int inspector_groups(float panel_width) {
    return panel_width>=INSPECTOR_WIDE_THRESHOLD?2:1;
}
static float inspector_group_budget(float panel_width) {
    /* Return the group's width plus the original inspector padding so existing
       numeric field calculations reserve only the actual parent padding. */
    float inner=panel_width-INSPECTOR_PAD_LEFT-INSPECTOR_PAD_RIGHT;
    return inspector_groups(panel_width)==1?panel_width:
        (inner-INSPECTOR_GROUP_GAP)/2+INSPECTOR_PAD_LEFT+INSPECTOR_PAD_RIGHT;
}
/* One budget for every single-value inspector field, whether or not it has a reset. */
static float inspector_control_width(float group_budget) {
    float w=group_budget-INSPECTOR_PAD_LEFT-INSPECTOR_PAD_RIGHT-INSPECTOR_RESET_WIDTH-INSPECTOR_CONTROL_GAP;
    return w>INSPECTOR_CONTROL_MAX?INSPECTOR_CONTROL_MAX:w>0?w:0;
}
static int inspector_columns(float panel_width,int fields) {
    float inner=panel_width-INSPECTOR_PAD_LEFT-INSPECTOR_PAD_RIGHT;
    float min_field=fields==3?114.0f:94.0f;
    if(fields>2&&inner>=min_field*fields+INSPECTOR_FIELD_GAP*(fields-1))return fields;
    return fields<2?fields:2;
}
static float inspector_field_width(float panel_width,int columns) {
    return (panel_width-INSPECTOR_PAD_LEFT-INSPECTOR_PAD_RIGHT-INSPECTOR_FIELD_GAP*(columns-1))/columns;
}
#endif
