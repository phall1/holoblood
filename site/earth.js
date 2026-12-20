// Orthographic projection shared by the GPU surface and the traffic overlay.
const rad = Math.PI / 180;
const clamp = (x,lo,hi) => Math.max(lo,Math.min(x,hi));
const capacity = 32;
const fragment = `#version 300 es
precision highp float;
uniform sampler2D base, pages;
uniform highp sampler2DArray tiles;
uniform vec2 size;
uniform float radius;
uniform mat3 camera;
out vec4 color;
const float pi=3.14159265;
vec3 surface(vec2 uv) {
  vec2 cell=uv*vec2(160.,80.);
  vec4 page=texture(pages,uv);
  if(page.r==0.) return textureLod(base,uv,0.).rgb;
  float factor=round(page.g*255.);
  vec2 local=clamp(fract(cell/factor),vec2(.001),vec2(.999));
  return textureLod(tiles,vec3(local,round(page.r*255.)-1.),0.).rgb;
}
void main(){
  vec2 p=(gl_FragCoord.xy-size*.5)/radius;
  float r=length(p);
  vec3 rim=vec3(.42,.71,1.);
  if(r>1.) {
    color=vec4(vec3(.023,.026,.033)+rim*.48*exp(-80.*(r-1.)),1.);
    return;
  }
  vec3 n=vec3(p,sqrt(max(0.,1.-r*r)));
  vec3 v=camera*n;
  vec2 uv=vec2(.5+atan(v.y,v.x)/(2.*pi),.5-asin(clamp(v.z,-1.,1.))/pi);
  float sun=dot(n,normalize(vec3(-.45,.48,1.)));
  vec3 land=surface(uv)*(.49+.8*max(0.,sun));
  float haze=pow(1.-n.z,3.);
  color=vec4(land+rim*(.74*haze+.045),1.);
}`;

function pipeline(gl) {
  const program=gl.createProgram();
  function attach(type,source) {
    const shader=gl.createShader(type);
    gl.shaderSource(shader,source);
    gl.compileShader(shader);
    if (!gl.getShaderParameter(shader,gl.COMPILE_STATUS)) throw Error(gl.getShaderInfoLog(shader));
    gl.attachShader(program,shader);
    gl.deleteShader(shader);
  }
  attach(gl.VERTEX_SHADER,`#version 300 es
    void main(){gl_Position=vec4(gl_VertexID==1?3.:-1.,gl_VertexID==2?3.:-1.,0.,1.);}`);
  attach(gl.FRAGMENT_SHADER,fragment);
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program,gl.LINK_STATUS)) throw Error(gl.getProgramInfoLog(program));
  gl.useProgram(program);
  return name=>gl.getUniformLocation(program,name);
}

function texture(gl,uniform,unit,filter,target=gl.TEXTURE_2D) {
  gl.uniform1i(uniform,unit);
  gl.activeTexture(gl.TEXTURE0+unit);
  gl.bindTexture(target,gl.createTexture());
  gl.texParameteri(target,gl.TEXTURE_MIN_FILTER,filter);
  gl.texParameteri(target,gl.TEXTURE_MAG_FILTER,filter);
  gl.texParameteri(target,gl.TEXTURE_WRAP_S,gl.CLAMP_TO_EDGE);
  gl.texParameteri(target,gl.TEXTURE_WRAP_T,gl.CLAMP_TO_EDGE);
}

// Each finest-level cell points to its sharpest resident tile. Coarser
// samples remain visible while finer requests are in flight.
function tileCache(gl,uniform,draw) {
  const slots=new Map(), table=new Uint8Array(160*80*2);
  texture(gl,uniform("pages"),1,gl.NEAREST);
  gl.texStorage2D(gl.TEXTURE_2D,1,gl.RG8,160,80);
  texture(gl,uniform("tiles"),2,gl.LINEAR,gl.TEXTURE_2D_ARRAY);
  gl.texStorage3D(gl.TEXTURE_2D_ARRAY,1,gl.RGBA8,512,512,capacity);
  function upload(key,image) {
    let slot=slots.size;
    if (slot===capacity) {
      const oldest=slots.keys().next().value;
      slot=slots.get(oldest);
      slots.delete(oldest);
    }
    gl.activeTexture(gl.TEXTURE2);
    gl.texSubImage3D(gl.TEXTURE_2D_ARRAY,0,0,0,slot,512,512,1,gl.RGBA,gl.UNSIGNED_BYTE,image);
    slots.set(key,slot);
    table.fill(0);
    for (const [id,index] of slots) mark(table,id,index);
    gl.activeTexture(gl.TEXTURE1);
    gl.texSubImage2D(gl.TEXTURE_2D,0,0,0,160,80,gl.RG,gl.UNSIGNED_BYTE,table);
    draw();
  }
  function touch(key) {
    if (!slots.has(key)) return false;
    const slot=slots.get(key);
    slots.delete(key);
    slots.set(key,slot);
    return true;
  }
  return {upload,touch};
}

function mark(table,key,slot) {
  const [z,y,x]=key.split("/").map(Number), step=2**(7-z);
  for (let j=y*step;j<(y+1)*step;j++) {
    for (let i=x*step;i<(x+1)*step;i++) {
      const k=2*(j*160+i);
      if (table[k+1] && table[k+1]<step) continue;
      table[k]=slot+1;
      table[k+1]=step;
    }
  }
}

function detail(cache) {
  let wanted=new Set(), queue=[], busy=0, timer;
  const root="https://gibs.earthdata.nasa.gov/wmts/epsg4326/best/BlueMarble_ShadedRelief/default/2004-07-01/500m/";
  const pending=new Set();
  async function load(key) {
    pending.add(key);
    busy++;
    try {
      const response=await fetch(root+key+".jpeg",{signal:AbortSignal.timeout(10000)});
      if (!response.ok || !wanted.has(key)) return;
      const image=await createImageBitmap(await response.blob());
      if (wanted.has(key)) cache.upload(key,image);
      image.close();
    } catch { /* The bundled mosaic always covers the whole globe. */ }
    finally {pending.delete(key);busy--;pump();}
  }
  function pump() {
    while (busy<4 && queue.length) load(queue.shift());
  }
  return keys=>{
    clearTimeout(timer);
    queue=[];
    wanted=new Set(keys.slice(0,capacity));
    timer=setTimeout(()=>{
      queue=[...wanted].filter(k=>!cache.touch(k) && !pending.has(k));
      pump();
    },140);
  };
}

function visibleTiles(width,height,radius,axes,level) {
  if (level<4) return [];
  const keys=new Map(), rows=5*2**(level-3);
  for (let j=-10;j<=10;j++) {
    for (let i=-16;i<=16;i++) {
      const x=i*width/(32*radius), y=j*height/(20*radius);
      const r2=x*x+y*y;
      if (r2>=1) continue;
      const v=k=>axes[k]*x+axes[k+3]*y+axes[k+6]*Math.sqrt(1-r2);
      const u=.5+Math.atan2(v(1),v(0))/(2*Math.PI);
      const t=.5-Math.asin(clamp(v(2),-1,1))/Math.PI;
      const key=`${level}/${Math.min(rows-1,Math.floor(t*rows))}/${Math.floor(u*rows*2)%(rows*2)}`;
      keys.set(key,Math.min(r2,keys.get(key)??Infinity));
    }
  }
  return [...keys.keys()].sort((a,b)=>keys.get(a)-keys.get(b));
}

export async function createEarth(canvas,overlay,redraw) {
  const image=new Image();
  image.src="/earth.webp";
  await image.decode();
  const gl=canvas.getContext("webgl2",{alpha:false,antialias:false,depth:false});
  if (!gl || gl.getParameter(gl.MAX_TEXTURE_SIZE)<image.width) throw Error("WebGL2 unavailable");
  const uniform=pipeline(gl);
  texture(gl,uniform("base"),0,gl.LINEAR);
  gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,gl.RGBA,gl.UNSIGNED_BYTE,image);
  let lon=0,lat=0,zoom=1,w,h,r,axes,scheduled=false;
  function draw() {
    if (scheduled || canvas.hidden) return;
    scheduled=true;
    requestAnimationFrame(()=>{
      scheduled=false;
      gl.drawArrays(gl.TRIANGLES,0,3);
    });
  }
  const request=detail(tileCache(gl,uniform,draw));
  function update(immediate=false) {
    w=canvas.clientWidth;
    h=canvas.clientHeight;
    r=.465*Math.min(w,h)*zoom;
    const scale=Math.min(devicePixelRatio,2);
    if (canvas.width!==Math.round(w*scale) || canvas.height!==Math.round(h*scale)) {
      canvas.width=Math.round(w*scale);
      canvas.height=Math.round(h*scale);
      gl.viewport(0,0,canvas.width,canvas.height);
    }
    const c=Math.cos(lon),s=Math.sin(lon),a=Math.cos(lat),b=Math.sin(lat);
    axes=[-s,c,0,-c*b,-s*b,a,c*a,s*a,b];
    gl.uniformMatrix3fv(uniform("camera"),false,axes);
    gl.uniform2f(uniform("size"),canvas.width,canvas.height);
    gl.uniform1f(uniform("radius"),r*scale);
    if (immediate) gl.drawArrays(gl.TRIANGLES,0,3);
    else draw();
    const level=clamp(Math.round(Math.log2(2*Math.PI*r*scale/5120))+3,3,7);
    request(visibleTiles(w,h,r,axes,level));
    document.getElementById("resolution").textContent=`${zoom.toFixed(1)}×`;
  }
  function project(lng,phi) {
    const d=lng*rad-lon,p=phi*rad,c=Math.cos(p),s=Math.sin(p),v=c*Math.cos(d);
    if (v*Math.cos(lat)+s*Math.sin(lat)<0) return null;
    return [w/2+r*c*Math.sin(d),h/2-r*(s*Math.cos(lat)-v*Math.sin(lat))];
  }
  let moving=false;
  function move(dx,dy,factor) {
    if (canvas.hidden) return;
    lon-=dx/(r*Math.max(.1,Math.cos(lat)));
    lat=clamp(lat+dy/r,-Math.PI/2,Math.PI/2);
    zoom=clamp(zoom*factor,1,64);
    if (moving) return;
    moving=true;
    requestAnimationFrame(()=>{
      moving=false;
      if (canvas.hidden) return;
      update(true);
      redraw();
    });
  }
  const dragged=gestures(overlay,canvas,move);
  return {project,update,dragged,zoom:factor=>move(0,0,factor),
    center(x,y){lon=x*rad;lat=y*rad;update();},
    stop(){request([]);}
  };
}

function gestures(target,canvas,move) {
  const points=new Map();
  let dragged=false;
  const gap=()=>{
    const [a,b]=points.values();
    return b ? Math.max(1,Math.hypot(a.clientX-b.clientX,a.clientY-b.clientY)) : 1;
  };
  target.onpointerdown=e=>{
    if (canvas.hidden) return;
    if (!points.size) dragged=false;
    points.set(e.pointerId,e);
    target.setPointerCapture(e.pointerId);
  };
  target.onpointermove=e=>{
    const old=points.get(e.pointerId);
    if (!old) return;
    const d=gap(), dx=e.clientX-old.clientX,dy=e.clientY-old.clientY;
    if (!dragged && Math.hypot(dx,dy)<4) return;
    dragged=true;
    points.set(e.pointerId,e);
    if (points.size>1) move(0,0,gap()/d);
    else move(dx,dy,1);
  };
  target.onlostpointercapture=e=>points.delete(e.pointerId);
  target.addEventListener("wheel",e=>{
    if (canvas.hidden) return;
    e.preventDefault();
    move(0,0,Math.exp(clamp(-e.deltaY*.002,-.5,.5)));
  },{passive:false});
  target.parentElement.onkeydown=e=>{
    if (canvas.hidden) return;
    const step={ArrowLeft:[40,0],ArrowRight:[-40,0],ArrowDown:[0,-40],ArrowUp:[0,40]}[e.key];
    if (!step) return;
    e.preventDefault();
    move(...step,1);
  };
  return ()=>dragged;
}
