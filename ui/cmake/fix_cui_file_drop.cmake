# Expose the pinned CUI's recorded OS drop coordinates (not the live pointer).
# Uses the same checked, idempotent source replacement helper as live resize.
function(dotstack_fix_cui_file_drop root)
  orca_resize_replace("${root}/include/cui/cui.h"
    [=[CUI_API int cui_dropped_file_count(cui_ctx *ui);]=]
    [=[CUI_API int cui_dropped_file_count(cui_ctx *ui);
/* Exact logical client coordinates of the most recent OS file drop. */
CUI_API cui_vec2 cui_dropped_file_pos(cui_ctx *ui);]=])
  orca_resize_replace("${root}/src/cui_core.c"
    [=[int cui_dropped_file_count(cui_ctx *ui) { return ui->drop_claimed ? 0 : ui->drop_count; }]=]
    [=[int cui_dropped_file_count(cui_ctx *ui) { return ui->drop_claimed ? 0 : ui->drop_count; }
cui_vec2 cui_dropped_file_pos(cui_ctx *ui) { return (cui_vec2){ui->drop_x, ui->drop_y}; }]=])
  orca_resize_replace("${root}/src/platform/cui_app_win32.c"
    [=[        DragQueryPoint(drop, &pt);]=]
    [=[        if (!DragQueryPoint(drop, &pt)) { pt.x = -1; pt.y = -1; }]=])
  message(STATUS "Applied dotStacK exact OS file drop position accessor")
endfunction()
