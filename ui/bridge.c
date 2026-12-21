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
typedef struct {
 uint32_t w,h,count,selected,busy,serial,pw,ph,cap,cap_state,frame,max_frame,codec,qp,main_slot;
 uint32_t audio_count,audio_choice; uint32_t fps[2]; uint64_t duration; uint32_t policy,bg[3];
 uint32_t rects[4][4],crop[4],media[2],fit,view,source_max,preset,margin,gap,effective[4],progress,exporting;
 int64_t trim[3];uint32_t eof,occupied[4];
 char status[1024],names[4][512],notes[1024],ff[1024];
} snapshot;
extern int32_t stack_snapshot(snapshot*);
extern int32_t stack_image(uint8_t*,size_t);
extern int32_t stack_audio_label(uint32_t,char*,size_t);
extern int32_t stack_import(uint32_t,const char*);
extern uint32_t stack_drop_target(const snapshot*,float,float,float,float,float,float);
extern int32_t stack_action(uint32_t,int64_t,int64_t,int64_t,int64_t);
extern int32_t stack_path(uint32_t,const char*);
typedef struct{
 cui_app *app; snapshot s;
 uint32_t serial,selected; cui_texture tex;
 char rect[4][24],crop[4][24],trim[3][24],width[24],height[24],margin[24],gap[24],qp[24],fpsn[24],fpsd[24],duration[24],hex[24]; cui_color gap_color;
 int preset,codec,main,fit,eof,policy,swap;
 float time,source_time,wheel; cui_rect board; int dragging,axis; uint32_t edge; float mx,my; uint32_t orig[4]; bool first;
} window;
static const char *presets[]={"Single","Left / right","Top / bottom","Three columns","Three rows","Left two / right one","Right two / left one","Top two / bottom one","Bottom two / top one","Four grid","Four columns","Four rows"};
static const char *codecs[]={"HEVC 10-bit","H.264 8-bit","AV1 10-bit"};
static const char *slots[]={"A","B","C","D"};
static const char *fits[]={"Cover - center","Contain - full"};
static const char *ends[]={"Background","Freeze"};
static const char *policies[]={"Shortest","Longest"};
static const char *letters[]={"A","B","C","D"};
static int64_t num(const char *v){char *end;long long n=strtoll(v,&end,10);return end==v||*end? -1:n;}
static void number(char *dst,int64_t n){snprintf(dst,24,"%lld",(long long)n);}
static void fields(window *w){
 snapshot *s=&w->s;unsigned i=s->selected;
 for(int j=0;j<4;j++){number(w->rect[j],s->rects[i][j]);number(w->crop[j],s->crop[j]);}
 for(int j=0;j<3;j++)number(w->trim[j],s->trim[j]);
 w->gap_color=(cui_color){(uint8_t)s->bg[0],(uint8_t)s->bg[1],(uint8_t)s->bg[2],255};snprintf(w->hex,24,"%02X%02X%02X",w->gap_color.r,w->gap_color.g,w->gap_color.b);
 number(w->width,s->w);number(w->height,s->h);number(w->qp,s->qp);number(w->fpsn,s->fps[0]);number(w->fpsd,s->fps[1]);number(w->duration,s->duration);
 if(s->preset<12)w->preset=s->preset;number(w->margin,s->margin);number(w->gap,s->gap);w->fit=s->fit;w->eof=s->eof;w->codec=s->codec;w->main=s->main_slot;w->policy=s->policy;
}
static void audio_select(cui_ctx *ui,const snapshot *s){
 // CUI copies labels to its frame arena; temporary list contains all probed audio streams.
 size_t n=s->audio_count;
 if(!n||n>INT32_MAX)return;
 char (*labels)[256]=calloc(n,sizeof(*labels));
 const char **items=calloc(n,sizeof(*items));
 if(!labels||!items){free(labels);free(items);cui_text(ui,"Audio list unavailable (memory allocation failed)",.width=CUI_FILL);return;}
 for(size_t i=0;i<n;i++){items[i]=labels[i];if(stack_audio_label((uint32_t)i,labels[i],sizeof(labels[i]))!=1){free(labels);free(items);return;}}
 int index=(int)s->audio_choice;
 if(cui_select(ui,"audio",items,(int)n,&index,.width=CUI_FILL,.label="Output audio track",.searchable=n>8,.disabled=s->busy))stack_action(21,index,0,0,0);
 free(labels);free(items);
}
static void dialog(window *w,int act){
 char path[32768]={0};cui_file_dialog_opts opts={0};opts.kind=(act==1||act==3||act==4)?CUI_FILE_SAVE:CUI_FILE_OPEN;
 opts.title=act==0?"Select patched FFmpeg":act==1?"Save project":act==2?"Open project":act==3?"Export MP4":act==4?"5-second test export":"Import source";
 if(act==0){opts.filter_name="FFmpeg";opts.filter="exe";}else if(act==1||act==2){opts.filter_name="Project";opts.filter="json";opts.default_name="project.json";}else if(act==3||act==4){opts.filter_name="MP4 video";opts.filter="mp4";opts.default_name=act==3?"output.mp4":"trial.mp4";}
 if(cui_app_file_dialog(w->app,&opts,path,sizeof(path))){
  if(act>=3&&act<=4&&strstr(w->s.notes,"inferred only unspecified fields")){
   if(MessageBoxW((HWND)cui_app_native_window(w->app),L"Source color metadata is missing. Accept the BT.709 / BT.601 assumptions shown in the inspector?",L"Confirm SDR defaults",MB_YESNO|MB_ICONQUESTION)!=IDYES)return;
  }
  if(act==5)stack_import(w->s.selected,path);else stack_path(act,path);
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
 if(event->kind==CUI_INPUT_FOCUS&&!event->focused){w->dragging=0;w->wheel=0;}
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
  if(!w->tex)cui_draw_rect(ui,box,CUI_CORNERS(0),s->occupied[i]?CUI_RGBA(0x35475aff):CUI_RGBA(0x23272eff));
  cui_draw_rect_border(ui,box,CUI_CORNERS(0),CUI_RGBA(0x00000000),i==s->selected?CUI_RGBA(0x74b8ffff):CUI_RGBA(0x9da9b8aa),i==s->selected?2:1);
  cui_draw_text(ui,CUI_FONT_MEDIUM,15,(cui_vec2){box.x+8,box.y+8},CUI_RGBA(0xffffffff),letters[i],1);
 }
}
static void canvas_input(cui_ctx *ui,window *w,cui_canvas_result result){
 snapshot *s=&w->s;cui_rect r=w->board;if(r.w<=0||s->busy)return;cui_vec2 m=cui_mouse_pos(ui);float px=(m.x-r.x)*s->w/r.w,py=(m.y-r.y)*s->h/r.h;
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
 if(result.hovered&&cui_mouse_clicked(ui,CUI_MOUSE_LEFT)&&px>=0&&py>=0&&px<s->w&&py<s->h){
  for(unsigned i=0;i<s->count;i++){uint32_t *p=s->rects[i];if(px>=p[0]&&px<p[0]+p[2]&&py>=p[1]&&py<p[1]+p[3]){
    stack_action(0,i,0,0,0);w->dragging=1;w->mx=px;w->my=py;memcpy(w->orig,p,sizeof(w->orig));w->axis=0;
    float xt=6*s->w/r.w,yt=6*s->h/r.h;
    if(p[0]>0&&fabsf(px-p[0])<xt){w->dragging=2;w->edge=p[0];}
    else if(p[0]+p[2]<s->w&&fabsf(px-p[0]-p[2])<xt){w->dragging=2;w->edge=p[0]+p[2];}
    else if(p[1]>0&&fabsf(py-p[1])<yt){w->dragging=2;w->edge=p[1];w->axis=1;}
    else if(p[1]+p[3]<s->h&&fabsf(py-p[1]-p[3])<yt){w->dragging=2;w->edge=p[1]+p[3];w->axis=1;}
    break;
  }}
 }
 if(w->dragging&&!cui_mouse_down(ui,CUI_MOUSE_LEFT)){
  int dx=(int)(px-w->mx)/2*2,dy=(int)(py-w->my)/2*2;
  if(abs(dx)+abs(dy)>2){if(w->dragging==2)stack_action(17,w->edge,(int64_t)w->edge+(w->axis?dy:dx),w->axis,0);else stack_action(4,(int64_t)w->orig[0]+dx,(int64_t)w->orig[1]+dy,w->orig[2],w->orig[3]);}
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
static void frame(cui_ctx *ui,void *data){
 window *w=data;snapshot *s=&w->s;
 int count=cui_dropped_file_count(ui);
 // Hit-test against the visible frame before refreshing the Rust snapshot.
 // CUI records the OS drop coordinates independently of subsequent mouse motion.
 uint32_t target=0;
 if(count>0&&!w->first){
  cui_vec2 pt=cui_dropped_file_pos(ui);cui_rect b=w->board;
  target=stack_drop_target(s,b.x,b.y,b.w,b.h,pt.x,pt.y);
 }
 if(stack_snapshot(s)!=1)return;
 if(count>0&&!s->busy&&s->count){
  if(w->first||target>=s->count)target=s->selected;
  int selected=-1;
  for(int i=0;i<count&&i<(int)s->count;i++){
   unsigned slot=(target+(unsigned)i)%s->count;
   if(stack_import(slot,cui_dropped_file(ui,i))==1&&selected<0)selected=(int)slot;
  }
  if(selected>=0)stack_action(0,selected,0,0,0);
  w->dragging=0;
  // Refresh geometry, selection and texture before this frame is drawn.
  if(stack_snapshot(s)!=1)return;
 }
 if(w->first||w->serial!=s->serial||w->selected!=s->selected){
  if(w->first||w->serial!=s->serial){if(w->tex)cui_image_destroy(ui,w->tex);w->tex=0;if(s->pw&&s->ph){size_t len=(size_t)s->pw*s->ph*4;uint8_t *p=malloc(len);if(p){if(stack_image(p,len)==1)w->tex=cui_image_create(ui,s->pw,s->ph,p);free(p);}}}
  if(w->selected!=s->selected)w->source_time=0;if(s->view)w->source_time=(float)s->frame;
  fields(w);w->serial=s->serial;w->selected=s->selected;w->first=false;
 }
 float panel=inspector_width(cui_viewport_size(ui).x);
 cui_column(ui,.width=CUI_FILL,.height=CUI_FILL,.pad=12,.gap=8,.bg=CUI_COLOR_BACKGROUND){
  cui_row(ui,.width=CUI_FILL,.gap=8,.align=CUI_ALIGN_CENTER){
   cui_canvas(ui,"brand",CUI_PX(28),CUI_PX(28),paint_logo,NULL,0);
   cui_text(ui,"dotStacK  /  M2",.font=CUI_FONT_MEDIUM,.width=CUI_FILL,.color=CUI_COLOR_ACCENT);
   if(cui_button(ui,"Open project",.disabled=s->busy))dialog(w,2);
   if(cui_button(ui,"Save project",.disabled=s->busy))dialog(w,1);
   if(cui_button(ui,"FFmpeg",.disabled=s->busy))dialog(w,0);
   if(cui_button(ui,"Recheck NVENC",.disabled=s->busy))stack_action(16,0,0,0,0);
  }
  cui_row(ui,.width=CUI_FILL,.gap=8){
   cui_select(ui,"preset",presets,12,&w->preset,.width=CUI_FILL);
   if(cui_button(ui,"Apply preset",.disabled=s->busy))stack_action(2,w->preset,s->margin,s->gap,0);
   cui_input(ui,"canvasW",w->width,24,.width=CUI_PX(65));
   cui_input(ui,"canvasH",w->height,24,.width=CUI_PX(65));
   if(cui_button(ui,"Resize",.disabled=s->busy))stack_action(3,num(w->width),num(w->height),0,0);
   if(cui_button(ui,"Undo",.disabled=s->busy))stack_action(13,0,0,0,0);
   if(cui_button(ui,"Redo",.disabled=s->busy))stack_action(14,0,0,0,0);
  }
  cui_row(ui,.width=CUI_FILL,.gap=8){
   cui_text(ui,"Spacing (px)",.color=CUI_COLOR_TEXT_SECONDARY);
   cui_input(ui,"margin",w->margin,24,.width=CUI_PX(88),.suffix="Margin");
   cui_input(ui,"gap",w->gap,24,.width=CUI_PX(88),.suffix="Gap");
   if(cui_button(ui,"Apply spacing",.disabled=s->busy))stack_action(20,num(w->margin),num(w->gap),0,0);
   cui_text(ui,"Gap / margin color",.color=CUI_COLOR_TEXT_SECONDARY);
   cui_disabled_scope(ui,s->busy){
    if(cui_color_picker(ui,"gap-color",&w->gap_color))snprintf(w->hex,24,"%02X%02X%02X",w->gap_color.r,w->gap_color.g,w->gap_color.b);
    cui_input(ui,"hex",w->hex,24,.width=CUI_PX(96),.prefix="#");
   }
   if(cui_button(ui,"Apply color",.disabled=s->busy)){
    const char *h=w->hex;if(*h=='#')h++;char *end;unsigned long rgb=strtoul(h,&end,16);
    if(strlen(h)!=6||strspn(h,"0123456789abcdefABCDEF")!=6||*end)stack_action(10,-1,-1,-1,0);
    else stack_action(10,(rgb>>16)&255,(rgb>>8)&255,rgb&255,0);
   }
  }
  cui_row(ui,.width=CUI_FILL,.height=CUI_FILL,.gap=10){
   cui_column(ui,.width=CUI_FILL,.height=CUI_FILL,.gap=5){
    window *ptr=w;cui_canvas_result c=cui_canvas(ui,"composition",CUI_FILL,CUI_FILL,paint,&ptr,sizeof(ptr));canvas_input(ui,w,c);
    cui_row(ui,.width=CUI_FILL,.gap=4){for(unsigned i=0;i<s->count;i++){cui_push_id_int(ui,i);if(cui_button(ui,letters[i],.variant=s->selected==i?CUI_BUTTON_PRIMARY:CUI_BUTTON_SECONDARY,.disabled=s->busy))stack_action(0,i,0,0,0);cui_text(ui,s->occupied[i]?"Loaded":"Empty",.color=CUI_COLOR_TEXT_SECONDARY);cui_pop_id(ui);}}
    float *cursor=s->view?&w->source_time:&w->time;uint32_t limit=s->view?s->source_max:s->max_frame;
    cui_slider(ui,s->view?"Source frame":"Output frame",cursor,0,(float)(limit?limit:1),.step=1,.show_value=true,.width=CUI_FILL,.disabled=s->busy||!limit);
    if(*cursor>limit)*cursor=(float)limit;
    cui_row(ui,.width=CUI_FILL,.gap=6){
     if(cui_button(ui,"GPU preview",.variant=CUI_BUTTON_PRIMARY,.disabled=s->busy))stack_action(11,(int64_t)w->time,0,0,0);
     if(cui_button(ui,"Previous",.disabled=s->busy||*cursor<=0)){(*cursor)--;stack_action(s->view?18:11,(int64_t)*cursor,0,0,0);}
     if(cui_button(ui,"Next",.disabled=s->busy||*cursor>=limit)){(*cursor)++;stack_action(s->view?18:11,(int64_t)*cursor,0,0,0);}if(s->view&&cui_button(ui,"Source refresh",.disabled=s->busy))stack_action(18,(int64_t)w->source_time,0,0,0);
     cui_text(ui,s->view?"Source: left draw / right move / wheel zoom / amber actual":w->tex?"GPU composite / bounded display readback":"Layout view / no current preview",.width=CUI_FILL,.color=CUI_COLOR_TEXT_SECONDARY);
    }
   }
   cui_scroll(ui,.id="inspector",.width=CUI_PX(panel),.height=CUI_FILL){
    cui_column(ui,.width=CUI_FILL,.gap=7,.pad=8,.pad_left=INSPECTOR_PAD_LEFT,.pad_right=INSPECTOR_PAD_RIGHT,.bg=CUI_COLOR_SURFACE_RAISED){
     cui_text(ui,"Selected source",.font=CUI_FONT_MEDIUM,.color=CUI_COLOR_ACCENT);
     cui_text(ui,s->occupied[s->selected]?s->names[s->selected]:"Drop a file onto a tile or select Import",.width=CUI_FILL);
     cui_row(ui,.width=CUI_FILL,.gap=5){
      if(cui_button(ui,"Import / replace",.disabled=s->busy))dialog(w,5);
      if(cui_button(ui,"Clear",.disabled=s->busy))stack_action(1,0,0,0,0);
     }
     cui_row(ui,.width=CUI_FILL,.gap=4){cui_select(ui,"swap",slots,4,&w->swap,.width=CUI_FILL);if(cui_button(ui,"Swap source",.disabled=s->busy))stack_action(15,w->swap,0,0,0);}
     cui_text(ui,"Layout rectangle (even pixels)",.font=CUI_FONT_MEDIUM);
     inputs4(ui,w->rect,"rect",panel);
     if(cui_button(ui,"Apply rectangle",.disabled=s->busy))stack_action(4,num(w->rect[0]),num(w->rect[1]),num(w->rect[2]),num(w->rect[3]));
     cui_text(ui,"Source crop (upright square pixels)",.font=CUI_FONT_MEDIUM);
     if(cui_button(ui,"GPU source / draw crop",.disabled=s->busy||!s->occupied[s->selected]))stack_action(18,(int64_t)fminf(w->source_time,s->source_max),0,0,0);
     inputs4(ui,w->crop,"crop",panel);
     if(cui_button(ui,"Apply crop",.disabled=s->busy||!s->occupied[s->selected]))stack_action(5,num(w->crop[0]),num(w->crop[1]),num(w->crop[2]),num(w->crop[3]));
     cui_select(ui,"fit",fits,2,&w->fit,.width=CUI_FILL);
     if(cui_button(ui,"Reset crop / apply fit",.disabled=s->busy))stack_action(6,w->fit,0,0,0);
     cui_text(ui,"Time (ms; out 0 = source end)",.width=CUI_FILL,.font=CUI_FONT_MEDIUM);
     const char *trim_labels[]={"In (ms)","Out (ms)","Shift (ms)"};char *trim_values[]={w->trim[0],w->trim[1],w->trim[2]};
     labeled_inputs(ui,trim_values,trim_labels,3,"trim",panel);
     cui_select(ui,"end",ends,2,&w->eof,.width=CUI_FILL);
     if(cui_button(ui,"Apply time",.disabled=s->busy))stack_action(7,num(w->trim[0]),num(w->trim[1]),num(w->trim[2]),w->eof);
     cui_text(ui,"Output",.font=CUI_FONT_MEDIUM,.color=CUI_COLOR_ACCENT);
     cui_select(ui,"codec",codecs,3,&w->codec,.width=CUI_FILL);
     char caps[96];snprintf(caps,sizeof(caps),"NVENC  HEVC %s  H264 %s  AV1 %s",s->cap&1?"OK":s->cap_state==2?"N/A":s->cap_state==1?"...":"--",s->cap&2?"OK":s->cap_state==2?"N/A":s->cap_state==1?"...":"--",s->cap&4?"OK":s->cap_state==2?"N/A":s->cap_state==1?"...":"--");cui_text(ui,caps,.width=CUI_FILL,.color=CUI_COLOR_TEXT_SECONDARY);
     cui_input(ui,"qp",w->qp,24,.width=CUI_FILL,.suffix="QP");
     audio_select(ui,s);
     cui_select(ui,"main",slots,s->count,&w->main,.width=CUI_FILL,.label="Main video");
     if(cui_button(ui,"Apply codec / main",.disabled=s->busy))stack_action(8,w->codec,num(w->qp),0,w->main);
     cui_text(ui,"CFR (0 = main) / duration ms (0 = auto)",.width=CUI_FILL);
     const char *timing_labels[]={"FPS numerator","FPS denominator","Duration (ms)"};char *timing_values[]={w->fpsn,w->fpsd,w->duration};
     labeled_inputs(ui,timing_values,timing_labels,3,"timing",panel);
     cui_select(ui,"duration policy",policies,2,&w->policy,.width=CUI_FILL);
     if(cui_button(ui,"Apply timing",.disabled=s->busy))stack_action(9,num(w->fpsn),num(w->fpsd),num(w->duration),w->policy);
     cui_text(ui,s->notes,.width=CUI_FILL,.color=CUI_COLOR_TEXT_SECONDARY);
    }
   }
  }
  if(s->exporting)cui_progress(ui,(float)s->progress/100.0f,.width=CUI_FILL);
  cui_text(ui,s->status,.width=CUI_FILL,.color=CUI_COLOR_TEXT_SECONDARY);
  cui_row(ui,.width=CUI_FILL,.gap=8){
   cui_text(ui,"SDR BT.709  |  GPU First",.width=CUI_FILL);
   if(cui_button(ui,"Cancel",.disabled=!s->busy))stack_action(12,0,0,0,0);
   if(cui_button(ui,"Test export 5s",.disabled=s->busy||!(s->cap&(1u<<s->codec))))dialog(w,4);
   if(cui_button(ui,"Export MP4",.variant=CUI_BUTTON_PRIMARY,.disabled=s->busy||!(s->cap&(1u<<s->codec))))dialog(w,3);
  }
 }
}
int stack_cui_run(void){
 window w={0};w.first=true;w.preset=1;strcpy(w.margin,"0");strcpy(w.gap,"0");
 cui_app_desc d={.title="dotStacK - M2 UI test",.width=1180,.height=760,.min_width=950,.min_height=600,.theme=CUI_THEME_DARK,.renderer=CUI_RENDERER_OPENGL,.continuous=true};
 w.app=cui_app_create(&d);if(!w.app)return 1;
 HWND hwnd=(HWND)cui_app_native_window(w.app);
 HINSTANCE instance=GetModuleHandleW(NULL);
 HICON large=(HICON)LoadImageW(instance,MAKEINTRESOURCEW(101),IMAGE_ICON,GetSystemMetrics(SM_CXICON),GetSystemMetrics(SM_CYICON),LR_SHARED);
 HICON small=(HICON)LoadImageW(instance,MAKEINTRESOURCEW(101),IMAGE_ICON,GetSystemMetrics(SM_CXSMICON),GetSystemMetrics(SM_CYSMICON),LR_SHARED);
 if(large)SendMessageW(hwnd,WM_SETICON,ICON_BIG,(LPARAM)large);
 if(small)SendMessageW(hwnd,WM_SETICON,ICON_SMALL,(LPARAM)small);
 cui_set_input_hook(cui_app_ui(w.app),crop_input_hook,&w);
 while(cui_app_frame(w.app)){frame(cui_app_ui(w.app),&w);cui_end_frame(cui_app_ui(w.app));}
 cui_set_input_hook(cui_app_ui(w.app),NULL,NULL);
 if(w.tex)cui_image_destroy(cui_app_ui(w.app),w.tex);cui_app_destroy(w.app);return 0;
}
