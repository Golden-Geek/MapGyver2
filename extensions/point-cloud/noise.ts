// The value and analytical derivative of a 3D gradient noise field.
// Propagate the derivative through each axis of quintic interpolation.
const helpers = `
vec4 cornerGradient(vec3 cell,vec3 offset){
    vec3 h=fract(cell*vec3(.1031,.1030,.0973));
    h+=dot(h,h.yxz+33.33);
    vec3 g=fract((h.xxy+h.yxx)*h.zyx)*2.-1.;
    g*=inversesqrt(max(dot(g,g),.00001));
    return vec4(dot(g,offset),g);
}
vec4 gradientMix(vec4 a,vec4 b,float w,vec3 dw){
    return mix(a,b,w)+vec4(0.,dw*(b.x-a.x));
}
vec4 perlin3(vec3 q){
    vec3 c=floor(q),p=fract(q);
    vec3 f=p*p*p*(p*(p*6.-15.)+10.);
    vec3 df=30.*p*p*(p-1.)*(p-1.);
    vec3 a=vec3(1.,0.,0.),b=a.zxy,d=a.yzx;
    vec4 ab=gradientMix(cornerGradient(c,p),cornerGradient(c+a,p-a),f.x,a*df.x);
    vec4 cd=gradientMix(cornerGradient(c+b,p-b),cornerGradient(c+a+b,p-a-b),f.x,a*df.x);
    vec4 ef=gradientMix(cornerGradient(c+d,p-d),cornerGradient(c+a+d,p-a-d),f.x,a*df.x);
    vec4 gh=gradientMix(cornerGradient(c+b+d,p-b-d),cornerGradient(c+a+b+d,p-a-b-d),f.x,a*df.x);
    return gradientMix(gradientMix(ab,cd,f.y,b*df.y),gradientMix(ef,gh,f.y,b*df.y),f.z,d*df.z);
}`;
const field = `
vec3 q=(p-center)*frequency+time*vec3(.19,.27,.11);
vec4 u=perlin3(q);
`;
export const noise = {
	helpers,
	programs: {
		Perlin: field + 'p+=amount*axis*u.x;',
		Curl: field + 'p+=amount*cross(u.yzw,axis);'
	}
};
