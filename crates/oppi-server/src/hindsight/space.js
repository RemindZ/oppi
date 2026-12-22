"use strict";
// A camera over the same graph as the list and the flat view. Coordinates
// are in scene units. Positive camera-space z points toward the viewer.
class HoppiCamera {
  spatial=true;
  available=false;
  fit=1;
  yaw=0;
  pitch=0;
  spinning=false;
  frame=0;
  tiltLimit=Math.PI/2-.02;

  constructor(paint){
    this.paint=paint;
    this.motion=matchMedia("(prefers-reduced-motion: reduce)");
    this.motion.addEventListener("change",()=>{if(this.motion.matches)this.stop();});
    document.addEventListener("visibilitychange",()=>{if(document.hidden)this.stop();});
    document.getElementById("spin").onclick=()=>this.spin();
  }

  updateButtons(){
    const space=this.spatial;
    for(const id of ["3d","2d"])document.getElementById("mode"+id).setAttribute("aria-pressed",String((id==="3d")===space));
    document.getElementById("map").classList.toggle("spatial",space);
    const spin=document.getElementById("spin");
    spin.disabled=!space||!this.available;
    const label=this.spinning?"Pause rotation":"Rotate automatically";
    spin.title=label;
    spin.setAttribute("aria-label",label);
    spin.setAttribute("aria-pressed",String(this.spinning));
    spin.querySelector("use").setAttribute("href",this.spinning?"#pause":"#play");
  }

  static lens(w,h){return Math.max(100,Math.max(w,h)*.96);}
  static perspective(z,lens){return lens/Math.max(.4*lens,lens-z);}

  project(points,w,h){
    if(!this.spatial)return points;
    const lens=HoppiCamera.lens(w,h);
    const a=Math.cos(this.yaw),b=Math.sin(this.yaw),c=Math.cos(this.pitch),d=Math.sin(this.pitch);
    this.toScreen=(px,py,pz)=>{
      const x=a*px+b*pz,back=a*pz-b*px;
      const y=c*py-d*back,z=c*back+d*py;
      const k=HoppiCamera.perspective(z,lens);
      return [x*k,y*k,z,k];
    };
    const result=new Map();
    let fit=1;
    for(const point of points.values()){
      const [x,y,z,k]=this.toScreen(point.x,point.y,point.z);
      const depth=Math.max(-1,Math.min(1,z/(lens*.38)));
      result.set(point.id,{...point,x,y,z,depth,radius:point.radius*(k+.19*depth)});
      // Leave space for a settled title below the projected field.
      fit=Math.min(fit,Math.max(40,w/2-21)/Math.max(1,Math.abs(x)),Math.max(36,h/2-(y>0?40:25))/Math.max(1,Math.abs(y)));
    }
    this.fit=fit;
    if(fit<1)for(const p of result.values()){p.x*=fit;p.y*=fit;}
    return result;
  }

  // A pair of coordinate circles gives even a sparse bank a horizon.
  // Their points use exactly the same projection as the notes.
  grid(w,h){
    const paths=["",""];
    const r=Math.min(w,h)*.418;
    for(let track=0;track<2;track++){
      const tilt=track?-.96:.47;
      let prior;
      for(let i=0;i<=96;i++){
        const angle=i*Math.PI/48;
        const x=r*Math.cos(angle),z=r*Math.sin(angle);
        const y=z*Math.sin(tilt);
        const [u,v,depth]=this.toScreen(x*.962-y*.272,x*.272+y*.962,z*Math.cos(tilt));
        const point=(u*this.fit).toFixed(1)+","+ (v*this.fit).toFixed(1);
        if(prior)paths[Number(depth>=0)]+="M"+prior+"L"+point;
        prior=point;
      }
    }
    return paths;
  }

  // Show camera orientation when the graph has few edges, too. The axis
  // colors belong to the compass only, never to the relationship legend.
  compass(){
    if(!this.spatial)return;
    const compass=document.getElementById("axes");
    const a=Math.cos(this.yaw),b=Math.sin(this.yaw),c=Math.cos(this.pitch),d=Math.sin(this.pitch);
    for(const [i,[x,y,z]] of [[a,b*d,-b*c],[0,c,d],[b,-a*d,a*c]].entries()){
      // A slight fixed bias makes the depth axis visible at the home angle.
      const u=x*.90+z*.43,v=-x*.15+y*.94+z*.31;
      const axis=compass.children[i];
      axis.setAttribute("opacity",String(.78+.21*z));
      axis.querySelector("line").setAttribute("x2",u*20);
      axis.querySelector("line").setAttribute("y2",v*20);
      axis.querySelector("circle").setAttribute("cx",u*20);
      axis.querySelector("circle").setAttribute("cy",v*20);
    }
  }

  setCount(count){
    this.available=count>1;
    if(!this.available)this.stop();
    this.updateButtons();
  }
  reset(){
    this.stop();
    this.yaw=this.pitch=0;
    this.updateButtons();
  }
  stop(){
    if(this.frame)cancelAnimationFrame(this.frame);
    this.frame=0;
    if(this.spinning){this.spinning=false;this.updateButtons();}
  }
  turn(yaw,pitch){
    this.yaw=yaw%(2*Math.PI);
    this.pitch=Math.min(this.tiltLimit,Math.max(-this.tiltLimit,pitch));
  }

  // Run only while in motion. Request time, never frame count, controls
  // rotation speed. Pausing, hiding the page and reduced motion stop the loop.
  animate(step){
    this.stop();
    let then, start;
    const run=now=>{
      if(then===undefined)start=then=now;
      else if(now-then<15){this.frame=requestAnimationFrame(run);return;}
      const dt=Math.min(.06,(now-then)/1000);
      then=now;
      const again=step((now-start)/1000,dt);
      this.paint();
      this.frame=again&&this.frame?requestAnimationFrame(run):0;
    };
    this.frame=requestAnimationFrame(run);
  }
  enter(){
    if(!this.spatial||this.motion.matches||document.hidden)return;
    this.animate(t=>{
      const v=Math.max(0,1-t/1.16);
      this.turn(-.48*v*v,.14*v*v);
      return v>0;
    });
  }
  spin(){
    if(!this.spatial||!this.available)return;
    if(this.spinning){this.stop();return;}
    this.animate((t,dt)=>{this.turn(this.yaw+dt*.19,this.pitch);return true;});
    this.spinning=true;
    this.updateButtons();
  }
  coast(vx,vy){
    if(!this.spatial||!this.available||this.motion.matches||Math.hypot(vx,vy)<.16)return;
    this.animate((t,dt)=>{
      const drag=Math.exp(-9*t)*dt;
      this.turn(this.yaw+vx*drag,this.pitch+vy*drag);
      return t<.49;
    });
  }
}
