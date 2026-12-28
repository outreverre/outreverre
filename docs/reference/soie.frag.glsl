#version 300 es
precision highp float; uniform vec2 uZ; uniform vec3 uC[4]; uniform float uSeed,uL; out vec4 o;
void main(){ vec2 p=vec2(gl_FragCoord.x,uZ.y-gl_FragCoord.y)/uZ.y; p-=vec2(uZ.x/uZ.y,1.)*.5; float c=cos(-.38),s=sin(-.38); vec2 q=vec2(c*p.x-s*p.y,s*p.x+c*p.y);
  vec3 col=mix(uC[0],uC[1],.35*smoothstep(-.9,.9,q.x));
  for(int i=0;i<7;i++){ float f=float(i),x=q.x;
    float k=-.62+f*.2+.17*sin(x*1.6+f*.85+uSeed)+.06*sin(x*3.7+f*1.9+uSeed*2.)+.02*sin(x*7.1-f+uSeed);
    float d=q.y-k; col*=1.-(uL>.5?.16:.6)*exp(-max(-d,0.)*8.)*step(d,0.);
    float a=smoothstep(0.,1.6/uZ.y,d); d=max(d,0.); float e=.5+.5*sin(x*1.5+f*2.3+uSeed*1.3); e*=e; float h=smoothstep(.1,.95,sin(x*1.2+f*1.45+uSeed*1.7));
    vec3 r=mix(uC[2],uC[3],h),b=mix(uC[1],uC[0],smoothstep(0.,.36,d));
    b*=1.+.1*sin(d*62.+3.*sin(x*4.+f))*exp(-d*6.);
    b+=(uL>.5?.35:1.)*r*e*(.62*exp(-d*13.)+.5*exp(-d*110.)); if(uL>.5) b=mix(b,r,e*.6*exp(-d*9.));
    col=mix(col,b,a); }
  col*=1.-(uL>.5?.05:.32)*dot(p,p); float g=fract(sin(dot(gl_FragCoord.xy,vec2(12.9898,78.233)))*43758.5453); o=vec4(col+(g-.5)/160.,1.); }
