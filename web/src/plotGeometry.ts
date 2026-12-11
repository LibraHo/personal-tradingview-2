type Engine={
 memory:WebAssembly.Memory;
 autoscale_log_digits(diff:number,log:number):number;
 autoscale_sources(count:number):number;
 autoscale_bounds(mode:number,edgeAbove:number,edgeBelow:number):void;
 pane_price_pan(endpoint:number,span:number,inner:number,start:number,current:number,inverted:boolean):number;
 pane_price_zoom(endpoint:number,low:number,high:number,height:number,start:number,current:number):number;
 axis_project(price:number,base:number,mode:number,raw:boolean,min:number,span:number,inner:number,bottom:number,height:number,invert:boolean):number;
 axis_unproject(y:number,min:number,span:number,inner:number,bottom:number,height:number,invert:boolean):number;
 axis_absolute(logical:number,base:number,mode:number):number;
 frame_enqueue(pending:boolean,scheduled:boolean):number;
 frame_pane_level(global:number,local:number):number;
 frame_scroll_progress(time:number,start:number,duration:number):number;
 frame_scroll_offset(progress:number,source:number,destination:number):number;
 frame_next_animation(start:number):number;
 frame_queue_buffer(count:number):number;
 frame_queue_merge(previous:number):number;
 frame_queue_order():number;
 frame_next(stage:number,level:number,pendingFull:boolean):number;
 pane_drag_unit(total:number,height:number):number;
 pane_drag_top(top:number,total:number,unit:number,delta:number):number;
 pane_touch_action(event:number,attached:boolean,tracking:boolean,visible:boolean,exit:boolean,onEnd:boolean):number;
 pane_track_coordinate(original:number,anchor:number,current:number):number;
 pane_crosshair_coordinate(value:number,size:number):number;
 pane_prevent_scroll(touch:boolean,longTap:boolean,tracking:boolean):boolean;
 pane_scroll_enabled(touch:boolean,mouse:boolean,horizontal:boolean,vertical:boolean):boolean;
 pane_scroll_move(stage:number,blocked:boolean,originX:number,originY:number,x:number,y:number,inertia:boolean):number;
 kinetic_samples():number;
 kinetic_add(spacing:number,position:number,time:number):void;
 kinetic_release(spacing:number,time:number):boolean;
 kinetic_position(start:number,speed:number,decay:number,log:number):number;
 kinetic_finished(time:number,start:number,duration:number):boolean;
 pane_layout_buffer(length:number):number;
 pane_layout(width:number,height:number,separators:number,totalStretch:number,ratio:number):void;
 pane_request_height(target:number,height:number):void;
 axis_labels(count:number):number;
 align_price_labels(center:number,height:number):void;
 signal_labels(count:number):number;
 select_signal_labels(width:number,focus:number):number;
 price_badge(right:boolean,mediaWidth:number,bitmapWidth:number,rx:number,ry:number,y:number,border:number,
  separator:number,tick:number,inner:number,outer:number,font:number,top:number,bottom:number,measured:number,correction:number):number;
 price_axis_frame(count:number):number;
 price_axis_border(left:boolean,width:number,size:number,ratio:number):void;
 price_axis_strokes(left:boolean,width:number,length:number,rx:number,ry:number):void;
 price_axis_text(left:boolean,width:number,length:number,padding:number):void;
 price_tick_span(base:number,initial:number,target:number):number;
 price_ticks_begin(high:number,low:number,span:number,minY:number,maxY:number,separation:number):void;
 price_tick_value():number;
 price_tick_accept(y:number):boolean;
 price_tick_advance(span:number):void;
 price_ticks_end():void;
 boundary_price(price:number,span:number):number;
 price_edge_collisions(first:number,last:number,top:number,bottom:number,spanPx:number):number;
 magnet_positions(count:number):number;
 magnet_nearest(y:number):number;
 pane_line_positions(count:number):number;
 pane_line_stroke(grid:boolean,scale:number,width:number,previousWidth:number,length:number,style:number):number;
 pane_line_count():number;
 tick_candidates(count:number):number;
 choose_ticks(distance:number,uniform:boolean):number;
 tick_count():number;
 time_tick_x(coord:number,ratio:number):number;
 time_tick_width(ratio:number):number;
 time_tick_height(length:number,ratio:number):number;
 time_badge(coord:number,width:number,measured:number,margin:number,border:number,tick:number,top:number,font:number,bottom:number,rx:number,ry:number):number;
 time_label_x(coord:number,textWidth:number,axisWidth:number):number;
 time_label_y(border:number,length:number,padding:number,font:number):number;
 tick_times(count:number):number;
 chart_business_day(year:number,monthIndex:number,day:number):number;
 chart_tick_type(weight:number,time:boolean,seconds:boolean):number;
 chart_date_input(length:number):number;
 chart_date_label(stamp:number,pattern:number,longMonth:number,clock:number):number;
 chart_date_size():number;
 tick_weights(hasPrevious:boolean,previous:number):number;
 emphasized_weight(max:number):number;
 line_points(count:number):number;
 line_path(spacing:number,rx:number,ry:number,lineType:number,dash:number,from:number,to:number,radius:number):number;
 line_command_count():number;
 line_point_distance(x:number,y:number,from:number,to:number,radius:number,singleWidth:number,singleRadius:number):number;
 line_stroke_distance(x:number,y:number,from:number,to:number,type:number,radius:number):number;
};

// Synchronous Canvas draws share scratch memory, including across indicators.
const engines=new WeakMap<WebAssembly.Module,Engine>();

export function plotGeometry(module:WebAssembly.Module){
 let engine=engines.get(module);
 if(!engine){
  engine=new WebAssembly.Instance(module,{canvas:{rect(){},label(){}}}).exports as unknown as Engine;
  engines.set(module,engine);
 }
 return engine;
}
