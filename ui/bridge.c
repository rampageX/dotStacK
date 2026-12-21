#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <cui/cui.h>
#include <cui/cui_app.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include "inspector_layout.h"
#include "inspector_controls.h"
#include "interaction.h"
typedef struct {
 uint32_t w,h,count,selected,busy,serial,pw,ph,cap,cap_state,frame,max_frame,codec,qp,main_slot;
 uint32_t audio_count,audio_choice; uint32_t fps[2]; uint64_t duration; uint32_t policy,bg[3];
 uint32_t rects[4][4],crop[4],media[2],fit,view,source_max,preset,margin,gap,effective[4],progress,exporting;
 int64_t trim[3];uint32_t eof,occupied[4],edit_revision,initial,pending_thumbs,thumb_version[4],thumb_size[4][2],thumb_frame[4];
 char status[1024],names[4][512],notes[1024],ff[1024];
} snapshot;
extern int32_t stack_snapshot(snapshot*);
extern int32_t stack_window_load(int32_t*);
extern int32_t stack_window_save(const int32_t*);
extern int32_t stack_image(uint8_t*,size_t);
extern int32_t stack_thumbnail(uint32_t,uint8_t*,size_t);
extern int32_t stack_audio_label(uint32_t,char*,size_t);
extern int32_t stack_import(uint32_t,const char*);
extern uint32_t stack_drop_target(const snapshot*,float,float,float,float,float,float);
extern int32_t stack_action(uint32_t,int64_t,int64_t,int64_t,int64_t);
extern int32_t stack_path(uint32_t,const char*);
extern int32_t stack_output_settings(int64_t,int64_t,int64_t,int64_t,int64_t,int64_t,int64_t);
typedef struct{
 cui_app *app; snapshot s;
 uint32_t serial,selected,edit_revision,thumb_version[4],last_view; cui_texture tex,thumbs[4];
 preview_seek seek; spacing_request spacing; int32_t placement[6]; uint32_t committed_margin,committed_gap; bool refresh_spacing; char drops[4][32768]; int first_drop; bool rectangle_open,crop_open,time_open,technical_open;
 char rect[4][24],crop[4][24],trim[3][24],width[24],height[24],margin[24],gap[24],qp[24],fpsn[24],fpsd[24],duration[24],hex[24]; cui_color gap_color;
 int preset,codec,main,fit,eof,policy,swap,tab,fps_mode;
 float time,source_time,wheel,split_ratio,split_grab; bool split_drag,split_hover,edge_hot; tile_edge_hit hover_edge; cui_rect board; int dragging,axis; uint32_t edge; float mx,my; uint32_t orig[4]; bool first;
} window;
static const char *presets[]={"Single","Left / right","Top / bottom","Three columns","Three rows","Left two / right one","Right two / left one","Top two / bottom one","Bottom two / top one","Four grid","Four columns","Four rows"};
static const char *codecs[]={"HEVC 10-bit","H.264 8-bit","AV1 10-bit"};
static const char *slots[]={"A","B","C","D"};
static const char *fits[]={"Cover - center","Contain - full"};
static const char *ends[]={"Show background","Hold last frame"};
static const char *policies[]={"Shortest video","Longest video"};
static const char *tabs[]={"Source","Output"};
static const char *frame_rates[]={"Follow main video","23.976 (24000/1001)","24","25","29.97 (30000/1001)","30","50","59.94 (60000/1001)","60","Custom..."};
static const char *letters[]={"A","B","C","D"};
static int64_t num(const char *v){char *end;long long n=strtoll(v,&end,10);return end==v||*end? -1:n;}
static void number(char *dst,int64_t n){snprintf(dst,24,"%lld",(long long)n);}
static void fields(window *w,bool global){
 snapshot *s=&w->s;unsigned i=s->selected;
 for(int j=0;j<4;j++){number(w->rect[j],s->rects[i][j]);number(w->crop[j],s->crop[j]);}
 for(int j=0;j<3;j++)format_seconds(w->trim[j],s->trim[j]);w->fit=s->fit;w->eof=s->eof;
 if(!global)return;
 w->gap_color=(cui_color){(uint8_t)s->bg[0],(uint8_t)s->bg[1],(uint8_t)s->bg[2],255};snprintf(w->hex,24,"%02X%02X%02X",w->gap_color.r,w->gap_color.g,w->gap_color.b);
 number(w->width,s->w);number(w->height,s->h);number(w->qp,s->qp);number(w->fpsn,s->fps[0]);number(w->fpsd,s->fps[1]);format_seconds(w->duration,(int64_t)s->duration);w->fps_mode=fps_preset(s->fps[0],s->fps[1]);
 if(s->preset<12)w->preset=s->preset;
 if(w->first||w->refresh_spacing||w->committed_margin!=s->margin||w->committed_gap!=s->gap){
  if(!w->spacing.pending){number(w->margin,s->margin);number(w->gap,s->gap);}w->committed_margin=s->margin;w->committed_gap=s->gap;w->refresh_spacing=false;
 }w->codec=s->codec;w->main=s->main_slot;w->policy=s->policy;
}
static void audio_select(cui_ctx *ui,const snapshot *s,float width){
 // CUI copies labels to its frame arena; temporary list contains all probed audio streams.
 size_t n=s->audio_count;
 if(!n||n>INT32_MAX)return;
 char (*labels)[256]=calloc(n,sizeof(*labels));
 const char **items=calloc(n,sizeof(*items));
 if(!labels||!items){free(labels);free(items);cui_text(ui,"Audio list unavailable (memory allocation failed)",.width=CUI_FILL);return;}
 for(size_t i=0;i<n;i++){items[i]=labels[i];if(stack_audio_label((uint32_t)i,labels[i],sizeof(labels[i]))!=1){free(labels);free(items);return;}}
 int index=(int)s->audio_choice;
 if(cui_select(ui,"audio",items,(int)n,&index,.width=CUI_PX(width),.searchable=n>8,.disabled=s->busy))stack_action(21,index,0,0,0);
 free(labels);free(items);
}
static void dialog(window *w,int act){
 char path[32768]={0};cui_file_dialog_opts opts={0};opts.kind=(act==1||act==3||act==4)?CUI_FILE_SAVE:CUI_FILE_OPEN;
 opts.title=act==0?"Select patched FFmpeg":act==1?"Save project":act==2?"Open project":act==3?"Export MP4":act==4?"5-second test export":"Import source";
 if(act==0){opts.filter_name="FFmpeg";opts.filter="exe";}else if(act==1||act==2){opts.filter_name="Project";opts.filter="json";opts.default_name="project.json";}else if(act==3||act==4){opts.filter_name="MP4 video";opts.filter="mp4";opts.default_name=act==3?"output.mp4":"trial.mp4";}
 if(cui_app_file_dialog(w->app,&opts,path,sizeof(path))){
  if(act>=3&&act<=4&&strstr(w->s.notes,"inferred only unspecified fields")){
   if(MessageBoxW((HWND)cui_app_native_window(w->app),L"Source color metadata is missing. Accept the BT.709 / BT.601 assumptions (Output / Technical details)?",L"Confirm SDR defaults",MB_YESNO|MB_ICONQUESTION)!=IDYES)return;
  }
  if(act==5){if(stack_import(w->s.selected,path)==1){w->seek.pending=false;w->time=w->source_time=0;}}else if(stack_path(act,path)==1&&act==2){w->refresh_spacing=true;w->spacing.pending=false;w->seek.pending=false;w->time=w->source_time=0;}
 }
}
static cui_rect board_rect(cui_rect r,uint32_t w,uint32_t h){
 if(!w||!h||r.w<=0||r.h<=0)return (cui_rect){0};float scale=fminf(r.w/(float)w,r.h/(float)h);float bw=w*scale,bh=h*scale;return (cui_rect){r.x+(r.w-bw)/2,r.y+(r.h-bh)/2,bw,bh};
}
static bool crop_input_hook(cui_ctx *ui,const cui_input_event *event,void *data){
 window *w=data;cui_rect r=w->board;
 if(event->kind==CUI_INPUT_SCROLL&&w->s.view&&!w->s.busy&&!w->dragging&&r.w>0){
  cui_vec2 m=cui_mouse_pos(ui);
  if(m.x>=r.x&&m.x<=r.x+r.w&&m.y>=r.y&&m.y<=r.y+r.h){w->wheel+=event->delta.y;return true;}
 }
 if(event->kind==CUI_INPUT_FOCUS&&!event->focused){w->dragging=0;w->wheel=0;w->split_drag=false;}
 return false;
}
static void paint(cui_ctx *ui,cui_rect area,void *data){
 window *w=*(window**)data;snapshot *s=&w->s;uint32_t bw=s->view?s->media[0]:s->w,bh=s->view?s->media[1]:s->h;cui_rect r=board_rect(area,bw,bh);w->board=r;if(r.w<=0)return;
 cui_draw_rect(ui,r,CUI_CORNERS(0),s->view?CUI_RGBA(0x090a0cff):(cui_color){(uint8_t)s->bg[0],(uint8_t)s->bg[1],(uint8_t)s->bg[2],255});if(w->tex)cui_draw_image(ui,w->tex,r,(cui_rect){0,0,1,1},CUI_CORNERS(0),CUI_RGBA(0xffffffff));
 if(s->view){
  uint32_t *p=s->crop;float x=p[0],y=p[1],cw=p[2],ch=p[3];
  if(w->dragging==3){cui_vec2 m=cui_mouse_pos(ui);float px=fminf(bw,fmaxf(0,(m.x-r.x)*bw/r.w)),py=fminf(bh,fmaxf(0,(m.y-r.y)*bh/r.h));x=fminf(w->mx,px);y=fminf(w->my,py);cw=fabsf(px-w->mx);ch=fabsf(py-w->my);}
  if(w->dragging==4){cui_vec2 m=cui_mouse_pos(ui);float px=fminf(bw,fmaxf(0,(m.x-r.x)*bw/r.w)),py=fminf(bh,fmaxf(0,(m.y-r.y)*bh/r.h));x=fminf(bw-cw,fmaxf(0,w->orig[0]+px-w->mx));y=fminf(bh-ch,fmaxf(0,w->orig[1]+py-w->my));}
  cui_rect box={r.x+r.w*x/bw,r.y+r.h*y/bh,r.w*cw/bw,r.h*ch/bh};
  cui_draw_rect_border(ui,box,CUI_CORNERS(0),CUI_RGBA(0x00000000),CUI_RGBA(0x74b8ffff),2);
  if(!w->dragging&&s->effective[2]&&memcmp(s->effective,s->crop,sizeof(s->crop))!=0){uint32_t *e=s->effective;cui_rect actual={r.x+r.w*e[0]/bw,r.y+r.h*e[1]/bh,r.w*e[2]/bw,r.h*e[3]/bh};cui_draw_rect_border(ui,actual,CUI_CORNERS(0),CUI_RGBA(0x00000000),CUI_RGBA(0xffb74dff),2);}
  return;
 }
 for(unsigned i=0;i<s->count;i++){uint32_t *p=s->rects[i];cui_rect box={r.x+r.w*p[0]/s->w,r.y+r.h*p[1]/s->h,r.w*p[2]/s->w,r.h*p[3]/s->h};
  if(!w->tex){
   cui_draw_rect(ui,box,CUI_CORNERS(0),s->occupied[i]?CUI_RGBA(0x35475aff):CUI_RGBA(0x23272eff));
   if(s->initial&&w->thumbs[i])cui_draw_image(ui,w->thumbs[i],box,(cui_rect){0,0,1,1},CUI_CORNERS(0),CUI_RGBA(0xffffffff));
  }
  cui_draw_rect_border(ui,box,CUI_CORNERS(0),CUI_RGBA(0x00000000),i==s->selected?CUI_RGBA(0x74b8ffff):CUI_RGBA(0x9da9b8aa),i==s->selected?2:1);
  cui_draw_text(ui,CUI_FONT_MEDIUM,15,(cui_vec2){box.x+8,box.y+8},CUI_RGBA(0xffffffff),letters[i],1);
 }
 if(!s->busy&&(w->dragging==2||w->edge_hot)){
  int axis=w->dragging==2?w->axis:w->hover_edge.axis;
  float edge=w->dragging==2?w->edge:w->hover_edge.edge;
  float size=axis?s->h:s->w,lo=0,hi=axis?s->w:s->h;
  if(w->dragging==2){
   cui_vec2 m=cui_mouse_pos(ui);float v=axis?(m.y-r.y)*s->h/r.h-w->my:(m.x-r.x)*s->w/r.w-w->mx;
   edge=fminf(size,fmaxf(0,edge+(int)v/2*2));
  }else if(w->hover_edge.slot>=0&&(unsigned)w->hover_edge.slot<s->count){
   uint32_t *p=s->rects[w->hover_edge.slot];lo=p[1-axis];hi=lo+p[3-axis];
  }
  cui_rect guide=axis?(cui_rect){r.x+r.w*lo/s->w,r.y+r.h*edge/size-1,r.w*(hi-lo)/s->w,2}:(cui_rect){r.x+r.w*edge/size-1,r.y+r.h*lo/s->h,2,r.h*(hi-lo)/s->h};
  cui_draw_rect(ui,guide,CUI_CORNERS(0),CUI_RGBA(0x74b8ffff));
 }
}
static void canvas_input(cui_ctx *ui,window *w,cui_canvas_result result){
 snapshot *s=&w->s;cui_rect r=w->board;w->edge_hot=false;if(r.w<=0||s->busy)return;cui_vec2 m=cui_mouse_pos(ui);float px=(m.x-r.x)*s->w/r.w,py=(m.y-r.y)*s->h/r.h;
 if(s->view){
  uint32_t mw=s->media[0],mh=s->media[1];if(!mw||!mh)return;
  px=fminf(mw,fmaxf(0,(m.x-r.x)*mw/r.w));py=fminf(mh,fmaxf(0,(m.y-r.y)*mh/r.h));
  if(w->wheel!=0&&!w->dragging){int steps=(int)w->wheel;if(steps){w->wheel-=steps;stack_action(19,0,0,steps,0);} }
  if(!w->dragging&&result.hovered&&cui_mouse_clicked(ui,CUI_MOUSE_RIGHT)&&m.x>=r.x&&m.x<=r.x+r.w&&m.y>=r.y&&m.y<=r.y+r.h){w->dragging=4;w->mx=px;w->my=py;memcpy(w->orig,s->crop,sizeof(w->orig));}
  if(w->dragging==4&&!cui_mouse_down(ui,CUI_MOUSE_RIGHT)){int dx=(int)(px-w->mx)/2*2,dy=(int)(py-w->my)/2*2;if(dx||dy)stack_action(19,dx,dy,0,0);w->dragging=0;return;}
  if(!w->dragging&&result.hovered&&cui_mouse_clicked(ui,CUI_MOUSE_LEFT)&&m.x>=r.x&&m.x<=r.x+r.w&&m.y>=r.y&&m.y<=r.y+r.h){w->dragging=3;w->mx=px;w->my=py;}
  if(w->dragging==3&&!cui_mouse_down(ui,CUI_MOUSE_LEFT)){
   int64_t x=(int64_t)fminf(w->mx,px)/2*2,y=(int64_t)fminf(w->my,py)/2*2;
   int64_t x2=(int64_t)fmaxf(w->mx,px)/2*2,y2=(int64_t)fmaxf(w->my,py)/2*2;
   if(x2-x>=2&&y2-y>=2)stack_action(5,x,y,x2-x,y2-y);
   w->dragging=0;
  }return;
 }
 if(w->dragging==3||w->dragging==4)w->dragging=0;w->wheel=0;
 tile_edge_hit hit={-1,0,0};
 if(result.hovered&&!w->dragging)hit=tile_edge_at(s->rects,s->count,s->selected,s->w,s->h,s->margin,s->gap,px,py,8*s->w/r.w,8*s->h/r.h);
 if(hit.slot>=0){w->edge_hot=true;w->hover_edge=hit;}
 if(w->dragging==2||hit.slot>=0)cui_set_cursor(ui,(w->dragging==2?w->axis:hit.axis)?CUI_CURSOR_RESIZE_NS:CUI_CURSOR_RESIZE_EW);
 else if(w->dragging==1)cui_set_cursor(ui,CUI_CURSOR_MOVE);
 if(!w->dragging&&result.hovered&&cui_mouse_clicked(ui,CUI_MOUSE_LEFT)&&px>=0&&py>=0&&px<s->w&&py<s->h){
  if(hit.slot>=0){
   stack_action(0,hit.slot,0,0,0);w->tab=0;w->seek.pending=false;w->dragging=2;w->mx=px;w->my=py;w->axis=hit.axis;w->edge=hit.edge;
  }else for(unsigned i=0;i<s->count;i++){uint32_t *p=s->rects[i];if(px>=p[0]&&px<p[0]+p[2]&&py>=p[1]&&py<p[1]+p[3]){
   stack_action(0,i,0,0,0);w->tab=0;w->seek.pending=false;w->dragging=1;w->mx=px;w->my=py;memcpy(w->orig,p,sizeof(w->orig));w->axis=0;break;
  }}
 }
 if(w->dragging&&!cui_mouse_down(ui,CUI_MOUSE_LEFT)){
  int dx=(int)(px-w->mx)/2*2,dy=(int)(py-w->my)/2*2;
  if(w->dragging==2){int delta=w->axis?dy:dx;if(delta)stack_action(17,w->edge,(int64_t)w->edge+delta,w->axis,0);}
  else if(abs(dx)+abs(dy)>2)stack_action(4,(int64_t)w->orig[0]+dx,(int64_t)w->orig[1]+dy,w->orig[2],w->orig[3]);
  w->dragging=0;
 }
}
static void labeled_inputs(cui_ctx *ui,char *const *values,const char *const *labels,int count,const char *id,float panel){
 int columns=inspector_columns(panel,count);
 float width=inspector_field_width(panel,columns);
 cui_push_id(ui,id);
 for(int i=0;i<count;i+=columns){
  cui_row(ui,.width=CUI_FILL,.gap=INSPECTOR_FIELD_GAP){
   for(int j=i;j<count&&j<i+columns;j++){
    cui_push_id_int(ui,j);
    cui_column(ui,.width=CUI_PX(width),.gap=2){
     cui_text(ui,labels[j],.width=CUI_FILL,.color=CUI_COLOR_TEXT_SECONDARY);
     cui_input(ui,"v",values[j],24,.width=CUI_PX(width));
    }
    cui_pop_id(ui);
   }
  }
 }
 cui_pop_id(ui);
}
static void inputs4(cui_ctx *ui,char a[4][24],const char *id,float panel){
 const char *labels[]={"X","Y","Width","Height"};
 char *values[]={a[0],a[1],a[2],a[3]};
 labeled_inputs(ui,values,labels,4,id,panel);
}
static void paint_logo(cui_ctx *ui,cui_rect r,void *data){
 (void)data;
 float scale=fminf(r.w,r.h)/32.0f, x=r.x+(r.w-32*scale)/2,y=r.y+(r.h-32*scale)/2;
 cui_color red=CUI_RGBA(0xe63b45ff);cui_corners round=CUI_CORNERS(1.25f*scale);
 cui_draw_rect(ui,(cui_rect){x+2*scale,y+2*scale,13*scale,28*scale},round,red);
 cui_draw_rect(ui,(cui_rect){x+17*scale,y+2*scale,13*scale,13*scale},round,red);
 cui_draw_rect(ui,(cui_rect){x+17*scale,y+17*scale,13*scale,13*scale},round,red);
}
static void paint_splitter(cui_ctx *ui,cui_rect r,void *data){
 window *w=*(window**)data;float x=r.x+r.w/2;
 cui_color color=w->split_drag||w->split_hover?CUI_RGBA(0x74b8ffff):CUI_RGBA(0x535962ff);
 cui_draw_rect(ui,(cui_rect){x-0.5f,r.y+2,1,r.h-4},CUI_CORNERS(0),color);
 if(r.h>=26)cui_draw_rect(ui,(cui_rect){x-1.5f,r.y+r.h/2-12,3,24},CUI_CORNERS(1.5f),color);
}
static void request_spacing(window *w,int64_t margin,int64_t gap){spacing_queue(&w->spacing,margin,gap);w->seek.pending=false;}
static void frame_body(cui_ctx *ui,void *data){
 window *w=data;snapshot *s=&w->s;
 int count=cui_dropped_file_count(ui);
 // Preserve the original painted drop target even when a preview worker is busy.
 uint32_t target=0;
 if(count>0&&!w->first){
  cui_vec2 pt=cui_dropped_file_pos(ui);cui_rect b=w->board;
  target=stack_drop_target(s,b.x,b.y,b.w,b.h,pt.x,pt.y);
 }
 if(stack_snapshot(s)!=1)return;
 if(count>0&&!s->exporting&&s->count){
  if(w->first||target>=s->count)target=s->selected;
  for(int i=0;i<count&&i<(int)s->count;i++){
   unsigned slot=(target+(unsigned)i)%s->count;
   snprintf(w->drops[slot],sizeof(w->drops[slot]),"%s",cui_dropped_file(ui,i));
  }
  w->first_drop=(int)target;w->seek.pending=false;w->dragging=0;
 }
 if(!s->busy&&w->first_drop>=0){
  int selected=-1;
  for(unsigned i=0;i<4;i++){
   unsigned slot=((unsigned)w->first_drop+i)%4;
   if(w->drops[slot][0]&&slot<s->count&&stack_import(slot,w->drops[slot])==1&&selected<0)selected=(int)slot;
   w->drops[slot][0]=0;
  }
  w->first_drop=-1;
  if(selected>=0){stack_action(0,selected,0,0,0);w->tab=0;w->seek.pending=false;w->time=w->source_time=0;}
  if(stack_snapshot(s)!=1)return;
 }
 bool changed=w->first||w->edit_revision!=s->edit_revision;
 bool selection=w->first||w->selected!=s->selected;
 if(changed||selection){fields(w,changed);w->edit_revision=s->edit_revision;w->selected=s->selected;}
 if(selection){w->source_time=0;if(w->seek.source)w->seek.pending=false;}
 if(w->first||w->serial!=s->serial){
  if(w->tex)cui_image_destroy(ui,w->tex);w->tex=0;
  if(s->pw&&s->ph){size_t len=(size_t)s->pw*s->ph*4;uint8_t *p=malloc(len);if(p){if(stack_image(p,len)==1)w->tex=cui_image_create(ui,s->pw,s->ph,p);free(p);}}
  w->serial=s->serial;
 }
 for(unsigned i=0;i<4;i++)if(w->first||w->thumb_version[i]!=s->thumb_version[i]){
  if(w->thumbs[i])cui_image_destroy(ui,w->thumbs[i]);w->thumbs[i]=0;
  uint32_t tw=s->thumb_size[i][0],th=s->thumb_size[i][1];
  if(tw&&th){size_t len=(size_t)tw*th*4;uint8_t *p=malloc(len);if(p){if(stack_thumbnail(i,p,len)==1)w->thumbs[i]=cui_image_create(ui,tw,th,p);free(p);}}
  w->thumb_version[i]=s->thumb_version[i];
 }
 if(s->view&&!w->last_view&&!w->seek.pending)w->source_time=(float)s->frame;
 w->last_view=s->view;
 bool have_source=false;for(unsigned i=0;i<s->count;i++)if(s->occupied[i])have_source=true;
 // Exact composite updates after layout edits, but never replace the independent opening thumbnails with a black frame.
 if(changed&&!s->initial&&!s->view&&!s->pw&&have_source&&!s->busy)seek_request(&w->seek,false,(uint32_t)fminf(w->time,s->max_frame),GetTickCount64());
 w->first=false;
 float viewport=cui_viewport_size(ui).x;
 if(w->split_drag){
  w->split_ratio=inspector_ratio_from_divider(viewport,cui_mouse_pos(ui).x-w->split_grab);
  if(!cui_mouse_down(ui,CUI_MOUSE_LEFT))w->split_drag=false;
 }
 float panel=inspector_width(viewport,w->split_ratio);
 bool wide=inspector_groups(panel)==2;
 float group_budget=inspector_group_budget(panel);
 float field_width=inspector_control_width(group_budget);
 cui_column(ui,.width=CUI_FILL,.height=CUI_FILL,.pad=WORKSPACE_PAD,.gap=8,.bg=CUI_COLOR_BACKGROUND){
  cui_row(ui,.width=CUI_FILL,.gap=8,.align=CUI_ALIGN_CENTER){
   cui_canvas(ui,"brand",CUI_PX(28),CUI_PX(28),paint_logo,NULL,0);
   cui_text(ui,"dotStacK  /  M2",.font=CUI_FONT_MEDIUM,.width=CUI_FILL,.color=CUI_COLOR_ACCENT);
   if(cui_button(ui,"Open project",.disabled=s->busy))dialog(w,2);
   if(cui_button(ui,"Save project",.disabled=s->busy))dialog(w,1);
   if(cui_button(ui,"FFmpeg",.disabled=s->busy))dialog(w,0);
   if(cui_button(ui,"Recheck NVENC",.disabled=s->busy))stack_action(16,0,0,0,0);
  }
  cui_row(ui,.width=CUI_FILL,.gap=8,.align=CUI_ALIGN_CENTER){
   cui_text(ui,"Canvas",.color=CUI_COLOR_TEXT_SECONDARY);
   cui_select(ui,"preset",presets,12,&w->preset,.width=CUI_FILL);
   if(cui_button(ui,"Apply preset",.disabled=s->busy))stack_action(2,w->preset,s->margin,s->gap,0);
   if(reset_button(ui,"reset-preset","Restore current preset geometry, preserving sources",s->busy))stack_action(25,0,0,0,0);
   cui_input(ui,"canvasW",w->width,24,.width=CUI_PX(65));
   cui_input(ui,"canvasH",w->height,24,.width=CUI_PX(65));
   if(cui_button(ui,"Resize",.disabled=s->busy))stack_action(3,num(w->width),num(w->height),0,0);
   if(reset_button(ui,"reset-size","Reset output size to 1920 x 1080",s->busy))stack_action(3,1920,1080,0,0);
   if(cui_button(ui,"Undo",.disabled=s->busy))stack_action(13,0,0,0,0);
   if(cui_button(ui,"Redo",.disabled=s->busy))stack_action(14,0,0,0,0);
  }
  cui_row(ui,.width=CUI_FILL,.gap=8,.align=CUI_ALIGN_CENTER){
   spacing_fields(ui,w->margin,w->gap);
   if(cui_button(ui,"Apply spacing",.disabled=s->exporting))request_spacing(w,num(w->margin),num(w->gap));
   if(reset_button(ui,"reset-spacing","Reset margin and gap to 0",s->exporting)){number(w->margin,0);number(w->gap,0);request_spacing(w,0,0);}
   cui_text(ui,"Space color",.color=CUI_COLOR_TEXT_SECONDARY);
   cui_disabled_scope(ui,s->busy){
    if(cui_color_picker(ui,"gap-color",&w->gap_color))snprintf(w->hex,24,"%02X%02X%02X",w->gap_color.r,w->gap_color.g,w->gap_color.b);
    cui_input(ui,"hex",w->hex,24,.width=CUI_PX(96),.prefix="#");
   }
   if(cui_button(ui,"Apply color",.disabled=s->busy)){
    const char *h=w->hex;if(*h=='#')h++;char *end;unsigned long rgb=strtoul(h,&end,16);
    if(strlen(h)!=6||strspn(h,"0123456789abcdefABCDEF")!=6||*end)stack_action(10,-1,-1,-1,0);
    else stack_action(10,(rgb>>16)&255,(rgb>>8)&255,rgb&255,0);
   }
   if(reset_button(ui,"reset-color","Reset gap / margin color to black",s->busy))stack_action(10,0,0,0,0);
  }
  cui_row(ui,.width=CUI_FILL,.height=CUI_FILL,.gap=0){
   cui_column(ui,.width=CUI_FILL,.height=CUI_FILL,.gap=5){
    window *ptr=w;cui_canvas_result c=cui_canvas(ui,"composition",CUI_FILL,CUI_FILL,paint,&ptr,sizeof(ptr));canvas_input(ui,w,c);
    cui_row(ui,.width=CUI_FILL,.gap=4){for(unsigned i=0;i<s->count;i++){cui_push_id_int(ui,i);if(cui_button(ui,letters[i],.variant=s->selected==i?CUI_BUTTON_PRIMARY:CUI_BUTTON_SECONDARY,.disabled=s->busy)){stack_action(0,i,0,0,0);w->tab=0;w->seek.pending=false;}cui_text(ui,s->occupied[i]?"Loaded":"Empty",.color=CUI_COLOR_TEXT_SECONDARY);cui_pop_id(ui);}}
    float *cursor=s->view?&w->source_time:&w->time;uint32_t limit=s->view?s->source_max:s->max_frame;
    if(*cursor>limit)*cursor=(float)limit;
    bool seek_disabled=s->exporting||s->cap_state==1||!have_source;
    bool moved=cui_slider(ui,s->view?"Source frame":"Output frame",cursor,0,(float)(limit?limit:1),.step=1,.show_value=true,.width=CUI_FILL,.disabled=seek_disabled||!limit);
    cui_rect track=cui_last_rect(ui);cui_vec2 mouse=cui_mouse_pos(ui);
    bool clicked=!seek_disabled&&s->initial&&cui_mouse_clicked(ui,CUI_MOUSE_LEFT)&&track.w>0&&mouse.x>=track.x&&mouse.x<track.x+track.w&&mouse.y>=track.y&&mouse.y<track.y+track.h;
    if(moved||clicked){
     if(*cursor>limit)*cursor=(float)limit;
     seek_request(&w->seek,s->view!=0,(uint32_t)*cursor,GetTickCount64());
    }
    cui_row(ui,.width=CUI_FILL,.gap=6){
     if((s->initial||s->view||(!s->pw&&!s->busy))&&cui_button(ui,"Timeline preview",.variant=CUI_BUTTON_PRIMARY,.disabled=seek_disabled)){seek_request(&w->seek,false,(uint32_t)w->time,GetTickCount64()-180);}
     if(cui_button(ui,"Previous",.disabled=seek_disabled||*cursor<=0)){(*cursor)--;seek_request(&w->seek,s->view!=0,(uint32_t)*cursor,GetTickCount64()-180);}
     if(cui_button(ui,"Next",.disabled=seek_disabled||*cursor>=limit)){(*cursor)++;seek_request(&w->seek,s->view!=0,(uint32_t)*cursor,GetTickCount64()-180);}
     char view[120];if(s->view)snprintf(view,sizeof(view),"Crop source | frame %u",s->frame);else if(s->initial)snprintf(view,sizeof(view),"Opening previews (independent)");else if(s->pw)snprintf(view,sizeof(view),"Timeline | frame %u",s->frame);else snprintf(view,sizeof(view),"Timeline preview");
     if(w->seek.pending)snprintf(view,sizeof(view),"Preview queued | frame %u",w->seek.frame);cui_text(ui,view,.width=CUI_FILL,.color=CUI_COLOR_TEXT_SECONDARY);
    }
   }
   window *split_ptr=w;
   cui_canvas_result divider=cui_canvas(ui,"inspector-divider",CUI_PX(WORKSPACE_DIVIDER),CUI_FILL,paint_splitter,&split_ptr,sizeof(split_ptr));
   w->split_hover=divider.hovered;
   inspector_split_press(&w->split_drag,&w->split_grab,cui_mouse_pos(ui).x,divider.rect.x+divider.rect.w/2,divider.pressed,cui_mouse_down(ui,CUI_MOUSE_LEFT));
   if(w->split_drag||w->split_hover)cui_set_cursor(ui,CUI_CURSOR_RESIZE_EW);
   cui_column(ui,.width=CUI_PX(panel),.height=CUI_FILL,.gap=5){
    cui_tabs(ui,"inspector-tabs",tabs,2,&w->tab,.variant=CUI_TABS_PILL,.full_width=true);
   cui_scroll(ui,.id=w->tab?"output-inspector":"source-inspector",.width=CUI_FILL,.height=CUI_FILL){
    cui_column(ui,.width=CUI_FILL,.gap=7,.pad=8,.pad_left=INSPECTOR_PAD_LEFT,.pad_right=INSPECTOR_PAD_RIGHT,.bg=CUI_COLOR_SURFACE_RAISED){
     if(w->tab==0){
     char source_title[32];snprintf(source_title,sizeof(source_title),"Source %s",letters[s->selected]);cui_text(ui,source_title,.font=CUI_FONT_MEDIUM,.color=CUI_COLOR_ACCENT);
     cui_text(ui,s->occupied[s->selected]?s->names[s->selected]:"Drop a file onto a tile or select Import",.width=CUI_FILL);
     cui_box(ui,.dir=wide?CUI_ROW:CUI_COLUMN,.width=CUI_FILL,.gap=INSPECTOR_GROUP_GAP){
     cui_column(ui,.width=CUI_FILL,.gap=7){
     cui_row(ui,.width=CUI_FILL,.gap=5){
      if(cui_button(ui,"Import / replace",.disabled=s->busy))dialog(w,5);
      if(cui_button(ui,"Clear",.disabled=s->busy))stack_action(1,0,0,0,0);
     }
     cui_row(ui,.width=CUI_FILL,.gap=4){if(w->swap>=(int)s->count)w->swap=0;cui_select(ui,"swap",slots,s->count,&w->swap,.width=CUI_FILL);if(cui_button(ui,"Swap source",.disabled=s->busy))stack_action(15,w->swap,0,0,0);}
     cui_disabled_scope(ui,s->busy||!s->occupied[s->selected]){
      inspector_label(ui,"Fit to tile");
      inspector_control_row(ui){
      if(cui_select(ui,"fit",fits,2,&w->fit,.width=CUI_PX(field_width)))stack_action(24,w->fit,0,0,0);
      if(reset_button(ui,"reset-fit","Reset fit to Cover - center",false))stack_action(24,0,0,0,0);
      }
      if(cui_button(ui,"Crop source")){w->seek.pending=false;stack_action(18,(int64_t)(s->initial?s->thumb_frame[s->selected]:fminf(w->source_time,s->source_max)),0,0,0);}
      if(cui_button(ui,"Reset crop"))stack_action(6,w->fit,0,0,0);
      if(s->view)cui_text(ui,"Draw crop: left drag | Move: right drag | Zoom: wheel",.width=CUI_FILL,.color=CUI_COLOR_TEXT_SECONDARY);
     }
     }
     cui_column(ui,.width=CUI_FILL,.gap=7){
     cui_accordion(ui,"Tile position / size",&w->rectangle_open){
      inputs4(ui,w->rect,"rect",group_budget);
      cui_row(ui,.width=CUI_FILL,.gap=4,.align=CUI_ALIGN_CENTER){
       if(cui_button(ui,"Apply rectangle",.disabled=s->busy))stack_action(4,num(w->rect[0]),num(w->rect[1]),num(w->rect[2]),num(w->rect[3]));
       if(reset_button(ui,"reset-layout","Reset tile geometry of current layout (keeps all sources)",s->busy))stack_action(25,0,0,0,0);
      }
     }
     cui_accordion(ui,"Exact crop coordinates",&w->crop_open){
      inputs4(ui,w->crop,"crop",group_budget);
      cui_row(ui,.width=CUI_FILL,.gap=4,.align=CUI_ALIGN_CENTER){
       if(cui_button(ui,"Apply crop",.disabled=s->busy||!s->occupied[s->selected]))stack_action(5,num(w->crop[0]),num(w->crop[1]),num(w->crop[2]),num(w->crop[3]));
       if(reset_button(ui,"reset-exact-crop","Reset crop to full source",s->busy||!s->occupied[s->selected]))stack_action(6,w->fit,0,0,0);
      }
     }
     cui_accordion(ui,"Trim / sync",&w->time_open){
      const char *trim_labels[]={"Start (s)","End (s, 0=auto)","Shift (s)"};char *trim_values[]={w->trim[0],w->trim[1],w->trim[2]};
      labeled_inputs(ui,trim_values,trim_labels,3,"trim",group_budget);
      inspector_label(ui,"When video ends");
      inspector_control_row(ui){cui_select(ui,"end",ends,2,&w->eof,.width=CUI_PX(field_width));}
      cui_row(ui,.width=CUI_FILL,.gap=4,.align=CUI_ALIGN_CENTER){
      if(cui_button(ui,"Apply trim",.disabled=s->busy||!s->occupied[s->selected])){
       int64_t in,out,shift;if(seconds_ms(w->trim[0],&in)&&seconds_ms(w->trim[1],&out)&&seconds_ms(w->trim[2],&shift))stack_action(7,in,out,shift,w->eof);else stack_action(23,0,0,0,0);
      }
      if(reset_button(ui,"reset-trim","Reset start / end / shift and end policy",s->busy||!s->occupied[s->selected]))stack_action(7,0,0,0,0);
      }
     }
     }
     }
     }else{
     cui_text(ui,"Output settings",.font=CUI_FONT_MEDIUM,.color=CUI_COLOR_ACCENT);
     cui_box(ui,.dir=wide?CUI_ROW:CUI_COLUMN,.width=CUI_FILL,.gap=INSPECTOR_GROUP_GAP){
     cui_column(ui,.width=CUI_FILL,.gap=7){
     inspector_label(ui,"Video encoder");
     inspector_control_row(ui){cui_select(ui,"codec",codecs,3,&w->codec,.width=CUI_PX(field_width));}
     char caps[96];snprintf(caps,sizeof(caps),"NVENC  HEVC %s  H264 %s  AV1 %s",s->cap&1?"OK":s->cap_state==2?"N/A":s->cap_state==1?"...":"--",s->cap&2?"OK":s->cap_state==2?"N/A":s->cap_state==1?"...":"--",s->cap&4?"OK":s->cap_state==2?"N/A":s->cap_state==1?"...":"--");cui_text(ui,caps,.width=CUI_FILL,.color=CUI_COLOR_TEXT_SECONDARY);
     inspector_label(ui,"Quality (QP)");
     inspector_control_row(ui){
      cui_input(ui,"qp",w->qp,24,.width=CUI_PX(field_width));
      if(reset_button(ui,"reset-encoder","Reset encoder to HEVC 10-bit and QP 22",s->busy))stack_action(26,0,0,0,0);
     }
     inspector_label(ui,"Output audio track");
     inspector_control_row(ui){
      audio_select(ui,s,field_width);
      if(reset_button(ui,"reset-audio","Reset audio to Mute",s->busy))stack_action(21,0,0,0,0);
     }
     }
     cui_column(ui,.width=CUI_FILL,.gap=7){
     inspector_label(ui,"Main video");
     inspector_control_row(ui){cui_select(ui,"main",slots,s->count,&w->main,.width=CUI_PX(field_width));}
     int old_fps=w->fps_mode;
     inspector_label(ui,"Output frame rate");
     inspector_control_row(ui){
     if(cui_select(ui,"frame rate",frame_rates,FPS_CUSTOM+1,&w->fps_mode,.width=CUI_PX(field_width))&&w->fps_mode==FPS_CUSTOM&&old_fps!=FPS_CUSTOM){
      number(w->fpsn,old_fps?fps_presets[old_fps][0]:30);number(w->fpsd,fps_presets[old_fps][1]);
     }
     if(reset_button(ui,"reset-timing","Reset frame rate, main video and duration",s->busy))stack_action(27,0,0,0,0);
     }
     if(w->fps_mode==FPS_CUSTOM){
      const char *labels[]={"Numerator","Denominator"};char *values[]={w->fpsn,w->fpsd};
      labeled_inputs(ui,values,labels,2,"custom fps",field_width+INSPECTOR_PAD_LEFT+INSPECTOR_PAD_RIGHT);
     }
     inspector_label(ui,"Duration (seconds; 0 = auto)");
     inspector_control_row(ui){cui_input(ui,"duration",w->duration,24,.width=CUI_PX(field_width));}
     if(strtod(w->duration,NULL)==0){inspector_label(ui,"Automatic duration");inspector_control_row(ui){cui_select(ui,"duration policy",policies,2,&w->policy,.width=CUI_PX(field_width));}}
     }
     }
     if(cui_button(ui,"Apply output settings",.disabled=s->busy)){
      int64_t ms;int64_t n=w->fps_mode==FPS_CUSTOM?num(w->fpsn):(int64_t)fps_presets[w->fps_mode][0];
      int64_t d=w->fps_mode==FPS_CUSTOM?num(w->fpsd):(int64_t)fps_presets[w->fps_mode][1];
      if(seconds_ms(w->duration,&ms)&&ms>=0&&n>=0&&d>0&&(w->fps_mode!=FPS_CUSTOM||n>0))stack_output_settings(w->codec,num(w->qp),w->main,n,d,ms,w->policy);else stack_action(23,0,0,0,0);
     }
     cui_accordion(ui,"Technical details",&w->technical_open){cui_text(ui,s->notes,.width=CUI_FILL,.color=CUI_COLOR_TEXT_SECONDARY);}
     }
    }
   }
   }
  }
  if(s->exporting)cui_progress(ui,(float)s->progress/100.0f,.width=CUI_FILL);
  cui_text(ui,w->spacing.pending?"Spacing queued until GPU operation completes":w->first_drop>=0?"Import queued until preview completes":s->status,.width=CUI_FILL,.color=CUI_COLOR_TEXT_SECONDARY);
  cui_row(ui,.width=CUI_FILL,.gap=8){
   cui_text(ui,"SDR BT.709  |  GPU First",.width=CUI_FILL);
   if(cui_button(ui,"Cancel",.disabled=!s->busy&&!w->seek.pending&&!s->pending_thumbs&&!w->spacing.pending)){w->spacing.pending=false;w->seek.pending=false;stack_action(12,0,0,0,0);}
   if(cui_button(ui,"Test export 5s",.disabled=s->busy||w->spacing.pending||!(s->cap&(1u<<s->codec))))dialog(w,4);
   if(cui_button(ui,"Export MP4",.variant=CUI_BUTTON_PRIMARY,.disabled=s->busy||w->spacing.pending||!(s->cap&(1u<<s->codec))))dialog(w,3);
  }
 }
 // Coalesce slider movement; at most one GPU operation, newest requested frame wins after worker completion.
 if(!w->dragging&&spacing_ready(&w->spacing,s->busy)){
  w->spacing.pending=false;w->seek.pending=false;
  if(stack_action(20,w->spacing.margin,w->spacing.gap,0,0)==1)w->refresh_spacing=true;
 }else if(!w->dragging&&!w->spacing.pending&&seek_ready(&w->seek,s->busy,GetTickCount64())){
  uint32_t limit=w->seek.source?s->source_max:s->max_frame;
  uint32_t frame=w->seek.frame<limit?w->seek.frame:limit;
  stack_action(w->seek.source?18:11,frame,0,0,0);w->seek.pending=false;
 }else if(!w->dragging&&!w->spacing.pending&&!s->busy&&!w->seek.pending&&s->initial&&s->pending_thumbs&&w->first_drop<0)stack_action(22,0,0,0,0);
}
static void capture_window(window *w){
 HWND hwnd=(HWND)cui_app_native_window(w->app);RECT r;
 if(!hwnd||IsIconic(hwnd))return;
 w->placement[4]=IsZoomed(hwnd)?1:0;
 if(!w->placement[4]&&GetWindowRect(hwnd,&r)){
  w->placement[0]=r.left;w->placement[1]=r.top;w->placement[2]=r.right;w->placement[3]=r.bottom;
 }
 w->placement[5]=(int32_t)lroundf(w->split_ratio*1000.0f);
}
static void restore_window(window *w,HWND hwnd){
 if(stack_window_load(w->placement)!=1){capture_window(w);return;}
 RECT r={w->placement[0],w->placement[1],w->placement[2],w->placement[3]};
 HMONITOR monitor=MonitorFromRect(&r,MONITOR_DEFAULTTONEAREST);MONITORINFO info={sizeof(info)};
 if(GetMonitorInfoW(monitor,&info)){
  RECT a=info.rcWork;int width=(int)fmin(r.right-r.left,a.right-a.left),height=(int)fmin(r.bottom-r.top,a.bottom-a.top);
  int x=(int)fmax(a.left,fmin(r.left,a.right-width)),y=(int)fmax(a.top,fmin(r.top,a.bottom-height));
  SetWindowPos(hwnd,NULL,x,y,width,height,SWP_NOZORDER|SWP_NOACTIVATE);
 }
 w->split_ratio=w->placement[5]/1000.0f;
 if(w->placement[4])ShowWindow(hwnd,SW_MAXIMIZE);
 capture_window(w);
}
static void frame(cui_ctx *ui,void *data){
 cui_app_set_live_frame_blocked(true);
 frame_body(ui,data);
 capture_window((window*)data);
 cui_app_set_live_frame_blocked(false);
}
int stack_cui_run(void){
 window w={0};w.split_ratio=INSPECTOR_DEFAULT_RATIO;w.first=true;w.first_drop=-1;w.preset=1;strcpy(w.margin,"0");strcpy(w.gap,"0");
 cui_app_desc d={.title="dotStacK - M2 UI test",.width=1180,.height=760,.min_width=950,.min_height=600,.theme=CUI_THEME_DARK,.renderer=CUI_RENDERER_OPENGL,.continuous=true};
 w.app=cui_app_create(&d);if(!w.app)return 1;
 HWND hwnd=(HWND)cui_app_native_window(w.app);
 restore_window(&w,hwnd);
 HINSTANCE instance=GetModuleHandleW(NULL);
 HICON large=(HICON)LoadImageW(instance,MAKEINTRESOURCEW(101),IMAGE_ICON,GetSystemMetrics(SM_CXICON),GetSystemMetrics(SM_CYICON),LR_SHARED);
 HICON small=(HICON)LoadImageW(instance,MAKEINTRESOURCEW(101),IMAGE_ICON,GetSystemMetrics(SM_CXSMICON),GetSystemMetrics(SM_CYSMICON),LR_SHARED);
 if(large)SendMessageW(hwnd,WM_SETICON,ICON_BIG,(LPARAM)large);
 if(small)SendMessageW(hwnd,WM_SETICON,ICON_SMALL,(LPARAM)small);
 cui_set_input_hook(cui_app_ui(w.app),crop_input_hook,&w);
 cui_app_set_live_frame(w.app,frame,&w);
 while(cui_app_frame(w.app)){frame(cui_app_ui(w.app),&w);cui_end_frame(cui_app_ui(w.app));}
 capture_window(&w);stack_window_save(w.placement);
 cui_app_set_live_frame(w.app,NULL,NULL);
 cui_set_input_hook(cui_app_ui(w.app),NULL,NULL);
 if(w.tex)cui_image_destroy(cui_app_ui(w.app),w.tex);for(int i=0;i<4;i++)if(w.thumbs[i])cui_image_destroy(cui_app_ui(w.app),w.thumbs[i]);cui_app_destroy(w.app);return 0;
}
