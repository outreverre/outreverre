#version 300 es
precision highp float;
uniform sampler2D uS; uniform vec2 uSz; uniform float uDpr,uRef,uL,uOn,uCl; uniform int uN; uniform vec4 uR[5]; uniform vec3 uM[5]; uniform vec3 uT; out vec4 o;
float rr(vec2 p,vec4 r,float k){ vec2 h=r.zw*.5,q=abs(p-r.xy-h)-h+k; return length(max(q,0.))+min(max(q.x,q.y),0.)-k; }
float map(vec2 p,out int id){ float d=1e5; id=0; for(int i=0;i<5;i++){ if(i>=uN) break; float e=rr(p,uR[i],uM[i].x); if(e<d){d=e;id=i;} } return d; }
vec3 tap(vec2 p,float l){ return textureLod(uS,clamp(p/uSz,vec2(.001),vec2(.999)),l).rgb; }
// Givre : spirale de 32 echantillons sur un niveau reduit.
vec3 frost(vec2 p,float s){ if(s<.6) return tap(p,0.); vec3 c=vec3(0.); float l=max(log2(s*uDpr*.42),0.),w=0.; for(int i=0;i<32;i++){ float f=(float(i)+.5)/32.,r=sqrt(f)*s*1.6,a=float(i)*2.39996,g=exp(-f*1.8); c+=tap(p+vec2(cos(a),sin(a))*r,l)*g; w+=g; } return c/w; }
void main(){ vec2 p=vec2(gl_FragCoord.x,uSz.y*uDpr-gl_FragCoord.y)/uDpr; vec3 sc=tap(p,0.); int id,j; float d=map(p,id);
  if(uOn<.5||d>70.){ o=vec4(sc,1.); return; }
  float sd=map(p-vec2(0.,10.),j); sc*=1.-(uL>.5?.16:.42)*exp(-max(sd,0.)/20.);
  float a=clamp(.5-d*uDpr,0.,1.); if(a<=0.){ o=vec4(sc,1.); return; }
  vec4 R=uR[id]; vec3 M=uM[id]; vec2 g=vec2(rr(p+vec2(.7,0.),R,M.x)-rr(p-vec2(.7,0.),R,M.x),rr(p+vec2(0.,.7),R,M.x)-rr(p-vec2(0.,.7),R,M.x)); g/=max(length(g),1e-4);
  // Bord convexe de 26 px au plus, n = 1.5. Le centre est plan, donc sans deviation.
  float b=min(26.,.42*min(R.z,R.w)),t=clamp(-d/b,0.,1.),u=1.-t,q=max(1.-u*u*u*u,.01),h=pow(q,.25),sl=min(u*u*u/pow(q,.75),3.);
  vec3 n=normalize(vec3(g*sl,1.)),I=vec3(0.,0.,-1.); float dep=(h*b+44.)*uRef;
  vec3 r1=refract(I,n,1./1.48),r2=refract(I,n,1./1.5),r3=refract(I,n,1./1.525);
  float s=mix(.4,M.y,smoothstep(.2,1.,t));
  vec3 c=vec3(frost(p+r1.xy/-r1.z*dep,s).r,frost(p+r2.xy/-r2.z*dep,s).g,frost(p+r3.xy/-r3.z*dep,s).b);
  float lu=dot(c,vec3(.3,.59,.11)); c=max(mix(vec3(lu),c,1.35),0.);
  c=mix(c,uT,clamp(M.z*uCl,0.,.95)*mix(.15,1.,smoothstep(0.,1.,t)));
  // Lumiere fixe : lisere fin en haut a gauche, rappel en bas a droite.
  float f=dot(g,normalize(vec2(-.55,-1.))),rim=smoothstep(1.6,.2,-d)*(.12+.88*f*f); c+=rim*(uL>.5?.7:.68); c+=.1*u*u*max(f,0.)+.05*u*u*max(-f,0.);
  o=vec4(mix(sc,c,a),1.); }
